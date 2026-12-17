//! Binary tarball download + SHA256 verify + extract → atomic release slot.
//!
//! Resolves "latest" from the website's release index when no version is
//! pinned, and from the GitHub Releases API when the index can't be read.
//! SHA-verifies the tarball against the sidecar `.sha256` (CI uploads both).
//! With `--artifacts <dir>` both come from that folder instead, under the
//! same names, and the tag comes from the tarball's name when none is pinned.
//! Extracts to a tempdir, stages the WHOLE release into
//! `$INSTALL_PREFIX/share/virtues/releases/<slot>/`, flips the `current`
//! symlink, and maintains the stable routing links every well-known path
//! resolves through (see virtues-core `cli/slots.rs` for the layout). The
//! installer is the ONLY creator of this layout; `virtues update` requires
//! it and `virtues rollback` flips within it.

use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

use crate::config::InstallConfig;
use crate::platform::shell::Staged;
use crate::steps::run_step;
use crate::ui;

/// The release tarball for one platform: `virtues-<tag>-<arch>-<os>.tar.gz`,
/// as the release workflows name it (`os` is `linux` or `darwin`).
pub(crate) fn tarball_name(version: &str, arch: &str, os: &str) -> String {
    format!("virtues-{version}-{arch}-{os}.tar.gz")
}

/// Where the assets of the release for `version` are downloaded from.
fn release_base(cfg: &InstallConfig, version: &str) -> String {
    match &cfg.download_base {
        Some(b) => b.clone(),
        None => format!(
            "https://github.com/{owner}/{repo}/releases/download/{version}",
            owner = cfg.github_owner,
            repo = cfg.github_repo,
        ),
    }
}

/// A release asset for `version`, checked against its `.sha256` sidecar:
/// read from `cfg.artifacts_dir` when the install has one, downloaded from
/// the release otherwise. Either way a missing or wrong checksum refuses.
pub(crate) async fn fetch_release_asset(cfg: &InstallConfig, version: &str, name: &str) -> Result<Vec<u8>> {
    let (bytes, expected) = match &cfg.artifacts_dir {
        Some(dir) => {
            let file = dir.join(name);
            ui::skip(&format!("Reading {name} from {}", dir.display()));
            let bytes = fs::read(&file).with_context(|| {
                format!("{} isn't readable. --artifacts must hold the release's assets under their own names", file.display())
            })?;
            let sha = fs::read_to_string(dir.join(format!("{name}.sha256"))).with_context(|| {
                format!("{name}.sha256 isn't in {} — every asset needs its checksum beside it", dir.display())
            })?;
            (bytes, sha)
        }
        None => download_with_sidecar(cfg, version, name).await?,
    };
    // This asset is extracted and installed as root, so it is the MOST
    // privileged artifact we fetch — it gets the same hard-fail the model
    // downloader below already uses, for the same reason: the release is
    // ours, so a missing sidecar is a packaging bug, not an optional nicety.
    //
    // This previously warned and continued when the sidecar fetch failed,
    // which meant anything that could suppress that one request (a captive
    // portal, a CDN edge 404, or an attacker serving a swapped tarball while
    // dropping the sidecar) silently downgraded verification to "HTTPS only"
    // — the weakest guarantee of the three download paths in this file, on
    // the one artifact that runs as root.
    let expected = expected
        .split_whitespace()
        .next()
        .ok_or_else(|| anyhow!("malformed sha256 sidecar"))?;
    let actual = sha256_hex(&bytes);
    if !expected.eq_ignore_ascii_case(&actual) {
        return Err(anyhow!("SHA256 mismatch on {name} — refusing to install"));
    }
    ui::ok("SHA256 verified");
    Ok(bytes)
}

/// `name` and its `.sha256` sidecar from the release for `version`.
async fn download_with_sidecar(cfg: &InstallConfig, version: &str, name: &str) -> Result<(Vec<u8>, String)> {
    let base = release_base(cfg, version);
    let url = format!("{base}/{name}");
    let sha_url = format!("{url}.sha256");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()?;

    ui::skip(&format!("Downloading {name}"));
    let bytes = client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("GET {url}"))?
        .error_for_status()?
        .bytes()
        .await?;
    ui::ok(&format!("Downloaded ({} MB)", bytes.len() / 1024 / 1024));

    let expected = client
        .get(&sha_url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .with_context(|| format!("GET {sha_url} — release must ship a .sha256 sidecar"))?
        .text()
        .await?;
    Ok((bytes.to_vec(), expected))
}

pub async fn download_binary(cfg: &mut InstallConfig, arch: &str, os: &str) -> Result<()> {
    let version = resolve_version(cfg, arch, os).await?;
    let tar_name = tarball_name(&version, arch, os);
    let tmpdir = tempfile::tempdir().context("creating tempdir")?;

    let bytes = fetch_release_asset(cfg, &version, &tar_name).await?;
    let tar_path = tmpdir.path().join(&tar_name);
    fs::write(&tar_path, &bytes).context("writing tarball to tempdir")?;

    // Extract.
    let mut cmd = Command::new("tar");
    cmd.args(["-xzf", tar_path.to_str().unwrap(), "-C", tmpdir.path().to_str().unwrap()]);
    run_step(&format!("Extract {tar_name}"), cmd).await?;

    // ── Stage the whole release into its slot ──────────────────────────
    // Slot id comes from the tarball's BUILD.json (<version>-<sha7>); older
    // tarballs without one get a timestamp suffix.
    let slot_id = read_slot_id(tmpdir.path(), &version);
    let share = cfg.share_virtues_dir();
    let releases = share.join("releases");
    let slot = releases.join(&slot_id);
    fs::create_dir_all(&releases).with_context(|| format!("creating {}", releases.display()))?;
    let _ = fs::remove_dir_all(&slot); // re-install of the same build starts clean

    fs::create_dir_all(&slot)?;
    // Binaries — exec bits set; only `virtues` is mandatory.
    install_executable(&tmpdir.path().join("virtues"), &slot.join("virtues"))?;
    let has_llama = tmpdir.path().join("llama-server").is_file();
    if has_llama {
        install_executable(&tmpdir.path().join("llama-server"), &slot.join("llama-server"))?;
    } else {
        ui::warn("llama-server not in tarball — inference sidecars unavailable from this release");
    }
    // The darwin tarball carries libpdfium itself (Linux fetches it from the
    // models release, `install::install_pdfium`).
    let has_pdfium = tmpdir.path().join(PDFIUM_DYLIB).is_file();
    if has_pdfium {
        fs::copy(tmpdir.path().join(PDFIUM_DYLIB), slot.join(PDFIUM_DYLIB))
            .with_context(|| format!("staging {PDFIUM_DYLIB}"))?;
    }
    if tmpdir.path().join("BUILD.json").is_file() {
        let _ = fs::copy(tmpdir.path().join("BUILD.json"), slot.join("BUILD.json"));
    }
    // The license texts stay beside the server they cover. A tarball built
    // before they shipped has none, so a missing file is skipped.
    for name in LICENSE_FILES {
        if tmpdir.path().join(name).is_file() {
            let _ = fs::copy(tmpdir.path().join(name), slot.join(name));
        }
    }
    // Directories, each staged under its slot name from the tarball's folder
    // of the same name.
    let staged_bins;
    {
        // (canonical slot name, tarball candidate names in preference order, exec?)
        let dirs: [(&str, &[&str], bool); 3] = [
            ("web", &["web"], false),
            ("skills", &["skills"], false),
            ("skills-bin", &["skills-bin"], true),
        ];
        let mut skills_bin_staged = false;
        for (canonical, candidates, is_exec) in dirs {
            let src = candidates
                .iter()
                .map(|c| tmpdir.path().join(c))
                .find(|p| p.is_dir());
            match src {
                Some(src) if is_exec => {
                    // Compiled action executables need their exec bits.
                    let dst = slot.join(canonical);
                    fs::create_dir_all(&dst)?;
                    for entry in fs::read_dir(&src)? {
                        let entry = entry?;
                        if entry.file_type()?.is_file() {
                            install_executable(&entry.path(), &dst.join(entry.file_name()))?;
                        }
                    }
                    skills_bin_staged = true;
                }
                Some(src) => copy_dir_all(&src, &slot.join(canonical))?,
                None => ui::warn(&format!("{canonical}/ not in tarball — skipped")),
            }
        }
        staged_bins = skills_bin_staged;
    }
    ui::ok(&format!("Staged release slot {slot_id}"));

    // ── Activate: flip `current`, maintain the routing symlinks ────────────
    // Every well-known path is a symlink resolving THROUGH `current`, so env
    // files and systemd units never change across releases; a flip moves
    // binary + web + skills together. force_symlink replaces whatever is
    // there — including the pre-slot real files/dirs of an older install
    // (this is the one-time layout adoption; unlink works on a running
    // binary's path, the process keeps its inode until restart).
    atomic_flip(&share, &slot)?;
    let current = share.join("current");
    force_symlink(&current.join("web"), &share.join("web"))?;
    force_symlink(&current.join("skills"), &share.join("skills"))?;
    // The links under the names before the rename to skills point at a
    // folder no slot has any more.
    for old in ["applets", "actions"] {
        let link = share.join(old);
        if link.is_symlink() {
            fs::remove_file(&link).with_context(|| format!("removing the link {}", link.display()))?;
        }
    }
    force_symlink(&current.join("virtues"), &cfg.binary_path())?;
    if has_llama {
        force_symlink(&current.join("llama-server"), &cfg.llama_binary_path())?;
    }
    if has_pdfium {
        force_symlink(&current.join(PDFIUM_DYLIB), &cfg.pdfium_lib_path())?;
    }
    if staged_bins {
        // The programs' folder is one path, libexec/virtues, as a link
        // through `current`.
        force_symlink(&current.join("skills-bin"), &cfg.skills_bin_dir())?;
    }
    ui::ok(&format!("Activated {slot_id} (current → releases/{slot_id})"));

    // Keep current + one previous; prune the rest.
    prune_slots(&share, 1);

    cfg.pinned_version = Some(version);
    Ok(())
}

/// Download a GGUF from the models release into the models dir, with a
/// progress bar (these are 0.6–1.2 GB) and mandatory SHA256 sidecar
/// verification. Files already on disk are skipped: they were verified
/// when fetched and are immutable afterwards — model updates ship under
/// NEW file names, never in place, which is what makes the skip safe.
pub async fn fetch_model(cfg: &InstallConfig, name: &str) -> Result<()> {
    let dest = cfg.models_dir().join(name);
    fetch_asset(cfg, name, dest).await
}

/// Download release asset `name` (from the models bucket) to an arbitrary
/// `dest`, SHA256-verified, skipping if already present. `fetch_model` is the
/// common case (into the GGUF models dir).
pub async fn fetch_asset(cfg: &InstallConfig, name: &str, dest: std::path::PathBuf) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    // The service account may own this folder, so root writes the download
    // without following a link there (`Staged`). On Linux the folder itself
    // may be a link: that account has sudo there, and a box can have its
    // models folder linked onto another disk by hand.
    let dest = match (cfg!(target_os = "linux"), dest.parent().and_then(|p| fs::canonicalize(p).ok()), dest.file_name()) {
        (true, Some(parent), Some(name)) => parent.join(name),
        _ => dest,
    };
    // For the same reason, on Linux a file that is itself a link to a real
    // one counts as present.
    let linked = cfg!(target_os = "linux") && dest.is_symlink() && fs::metadata(&dest).is_ok_and(|m| m.is_file() && m.len() > 0);
    let Some(mut staged) = (if linked { None } else { Staged::begin(&dest)? }) else {
        ui::skip(&format!("Model already present: {name}"));
        return Ok(());
    };

    let url = format!("{}/{name}", cfg.models_base);
    let client = reqwest::Client::builder()
        // Whole-request timeout; generous because this covers the full
        // body transfer of a ~1 GB file on a slow home link.
        .timeout(Duration::from_secs(3600))
        .build()?;

    let mut resp = client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("GET {url}"))?
        .error_for_status()?;

    let pb = match resp.content_length() {
        Some(total) => {
            let pb = indicatif::ProgressBar::new(total);
            pb.set_style(
                indicatif::ProgressStyle::with_template(
                    "  {spinner:.dim} {msg} {bytes}/{total_bytes} ({bytes_per_sec})",
                )
                .unwrap(),
            );
            pb
        }
        None => indicatif::ProgressBar::new_spinner(),
    };
    pb.set_message(name.to_string());

    // Stream to a temp file in the destination dir (same-filesystem rename
    // at the end), hashing as we go — never the whole GGUF in memory.
    let mut hasher = Sha256::new();
    {
        use std::io::Write;
        while let Some(chunk) = resp.chunk().await? {
            hasher.update(&chunk);
            staged.file().write_all(&chunk).context("writing model chunk")?;
            pb.inc(chunk.len() as u64);
        }
    }
    pb.finish_and_clear();
    let actual = hex::encode(hasher.finalize());

    // The models release is ours, so a missing sidecar is a packaging bug,
    // not an optional nicety — hard-fail rather than install unverified.
    let sha_url = format!("{url}.sha256");
    let expected = client
        .get(&sha_url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .with_context(|| format!("GET {sha_url} — models release must ship .sha256 sidecars"))?
        .text()
        .await?;
    let expected = expected
        .split_whitespace()
        .next()
        .ok_or_else(|| anyhow!("malformed sha256 sidecar for {name}"))?;
    if !expected.eq_ignore_ascii_case(&actual) {
        staged.discard();
        return Err(anyhow!("SHA256 mismatch on {name} — refusing to install"));
    }

    staged.install()?;
    ui::ok(&format!("Model downloaded + verified: {name}"));
    Ok(())
}

/// Install an executable to `dst` atomically, tolerating the common case where
/// `dst` is a CURRENTLY-RUNNING binary (the systemd service). A plain
/// `fs::copy` opens the destination with `O_TRUNC`, which the kernel refuses
/// with ETXTBSY ("text file busy") while the file is being executed — that's
/// the update failure on a live box. Instead, stage the new bytes in a temp
/// file in the SAME directory (so the rename stays on one filesystem) and
/// `rename(2)` it over the target: rename only swaps the directory entry, so a
/// running process keeps its old inode and the next exec picks up the new file.
/// No need to stop the service to update.
fn install_executable(src: &Path, dst: &Path) -> Result<()> {
    let dir = dst.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).ok();
    let name = dst.file_name().and_then(|s| s.to_str()).unwrap_or("virtues");
    let tmp = dir.join(format!(".{name}.new"));
    let _ = fs::remove_file(&tmp); // clear any stale temp from a prior aborted run
    fs::copy(src, &tmp)
        .with_context(|| format!("staging {} → {}", src.display(), tmp.display()))?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))
        .with_context(|| format!("chmod 0755 {}", tmp.display()))?;
    fs::rename(&tmp, dst).with_context(|| {
        format!("install {} → {} (atomic rename)", src.display(), dst.display())
    })?;
    Ok(())
}

/// The release tag to install: `--version`, then `VIRTUES_VERSION`, then the
/// tag in the server tarball's name when the assets come from a folder, then
/// the newest release.
pub(crate) async fn resolve_version(cfg: &InstallConfig, arch: &str, os: &str) -> Result<String> {
    if let Some(v) = &cfg.pinned_version {
        return Ok(v.clone());
    }
    if let Ok(v) = std::env::var("VIRTUES_VERSION") {
        if v != "latest" && !v.is_empty() {
            return Ok(v);
        }
    }
    if let Some(dir) = &cfg.artifacts_dir {
        let names = fs::read_dir(dir)
            .with_context(|| format!("reading {}", dir.display()))?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok());
        return tag_in_folder(names, arch, os).map_err(|why| anyhow!("{why} in {}. {}", dir.display(), PIN_HINT));
    }
    let repo = format!("{}/{}", cfg.github_owner, cfg.github_repo);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("virtues-installer")
        .build()?;
    let releases = match index_releases(&client, &repo).await {
        Ok(releases) => releases,
        Err(why) => {
            ui::skip(&format!("The release index at {RELEASE_INDEX_URL} can't be used ({why}). Asking GitHub instead"));
            let api = format!("https://api.github.com/repos/{repo}/releases?per_page=30");
            let json: serde_json::Value = client
                .get(&api)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            json.as_array().cloned().ok_or_else(|| anyhow!("{api} did not answer with a list"))?
        }
    };
    newest_stable_server_tag(&releases, arch, os).ok_or_else(|| {
        anyhow!("No stable release has a server for this machine yet ({arch} {os}). {PIN_HINT}")
    })
}

/// The website's copy of the release list. It reads GitHub with its own token
/// and serves the answer from a cache, so an install does not spend the
/// network's 60 unauthenticated GitHub API requests an hour. It lists
/// releases only: the files still download from GitHub, and each is checked
/// against the `.sha256` file published beside it there.
const RELEASE_INDEX_URL: &str = "https://virtues.com/releases.json";

/// The only index format this installer reads.
const RELEASE_INDEX_SCHEMA: u64 = 1;

/// The releases from [`RELEASE_INDEX_URL`] for `repo` (`owner/name`), or why
/// they can't be used. An installer pointed at another repo skips the index,
/// because the index only lists this one.
async fn index_releases(client: &reqwest::Client, repo: &str) -> Result<Vec<serde_json::Value>, String> {
    let resp = client.get(RELEASE_INDEX_URL).send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let body = resp.bytes().await.map_err(|e| format!("read body: {e}"))?;
    releases_from_index(status, &body, repo)
}

/// Check one answer from [`RELEASE_INDEX_URL`]. Any `Err` sends the caller to
/// GitHub's API: a non-200 status, a body that isn't JSON, a schema other than
/// [`RELEASE_INDEX_SCHEMA`], an index for another repo, or an asset URL
/// outside `https://github.com/<repo>/releases/download/`.
fn releases_from_index(status: u16, body: &[u8], repo: &str) -> Result<Vec<serde_json::Value>, String> {
    if status != 200 {
        return Err(format!("status {status}"));
    }
    let index: serde_json::Value = serde_json::from_slice(body).map_err(|e| format!("not JSON: {e}"))?;
    match index.get("schema").and_then(|v| v.as_u64()) {
        Some(RELEASE_INDEX_SCHEMA) => {}
        other => return Err(format!("schema {other:?}, expected {RELEASE_INDEX_SCHEMA}")),
    }
    if index.get("repo").and_then(|v| v.as_str()) != Some(repo) {
        return Err(format!("the index lists {:?}, not {repo}", index.get("repo")));
    }
    let releases = index
        .get("releases")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "no releases array".to_string())?;
    let prefix = format!("https://github.com/{repo}/releases/download/");
    for r in releases {
        let tag = r.get("tag_name").and_then(|v| v.as_str()).ok_or("a release has no tag_name")?;
        for asset in r.get("assets").and_then(|a| a.as_array()).into_iter().flatten() {
            let url = asset.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or("");
            if !url.starts_with(&prefix) {
                return Err(format!("{tag} has an asset at {url:?}, outside {prefix}"));
            }
        }
    }
    Ok(releases.clone())
}

/// The newest stable box release that carries a server for `arch` and `os`.
///
/// GitHub's `releases/latest` is whichever release GitHub flagged, and one
/// repo publishes the box, the desktop apps and the model bucket, so that
/// answer is often not a box release at all. This takes only a box tag (`v`
/// and a digit), the rule `bootstrap.sh`'s `resolve_tag` and the updater's
/// `is_box_tag` use, and only one whose release carries this machine's
/// tarball: a release ships without its macOS assets when the macOS build
/// fails. Newest means the latest `published_at`, because GitHub's own list is
/// not reliably newest-first.
fn newest_stable_server_tag(releases: &[serde_json::Value], arch: &str, os: &str) -> Option<String> {
    let mut best: Option<(&str, &str)> = None;
    for r in releases {
        let flag = |k: &str| r.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        if flag("draft") || flag("prerelease") {
            continue;
        }
        let Some(tag) = r.get("tag_name").and_then(|v| v.as_str()) else { continue };
        if !tag.strip_prefix('v').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())) {
            continue;
        }
        let server = tarball_name(tag, arch, os);
        let carries = r
            .get("assets")
            .and_then(|a| a.as_array())
            .is_some_and(|a| a.iter().any(|x| x.get("name").and_then(|n| n.as_str()) == Some(server.as_str())));
        if !carries {
            continue;
        }
        let published = r.get("published_at").and_then(|v| v.as_str()).unwrap_or("");
        if best.is_none_or(|(_, at)| published > at) {
            best = Some((tag, published));
        }
    }
    best.map(|(tag, _)| tag.to_string())
}

/// The darwin release's PDF library, at the top of its tarball.
pub(crate) const PDFIUM_DYLIB: &str = "libpdfium.dylib";

/// The license texts at the top of a release tarball: the server's, and the
/// one for the files around it.
const LICENSE_FILES: [&str; 2] = ["LICENSE", "LICENSE-MIT"];

const PIN_HINT: &str = "Name the release with --version vX.Y.Z.";

/// The one release tag among `names` that a server tarball for `arch` and
/// `os` carries. The Postgres archive (`virtues-postgres-18-…`) has the same
/// shape and is not a server tarball.
fn tag_in_folder(names: impl Iterator<Item = String>, arch: &str, os: &str) -> Result<String, String> {
    let suffix = format!("-{arch}-{os}.tar.gz");
    let mut tags: Vec<String> = names
        .filter_map(|n| n.strip_prefix("virtues-")?.strip_suffix(&suffix).map(str::to_string))
        .filter(|tag| !tag.is_empty() && !tag.starts_with("postgres-"))
        .collect();
    tags.sort();
    tags.dedup();
    match tags.as_slice() {
        [tag] => Ok(tag.clone()),
        [] => Err(format!("There is no {}", tarball_name("<tag>", arch, os))),
        many => Err(format!("There are several releases ({})", many.join(", "))),
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst.join(entry.file_name()))?;
        } else if ty.is_file() {
            let mut from = fs::File::open(entry.path())?;
            let mut bytes = Vec::new();
            from.read_to_end(&mut bytes)?;
            fs::write(dst.join(entry.file_name()), bytes)?;
        }
    }
    Ok(())
}

/// Slot directory name for this tarball: `<version>-<sha7>` from BUILD.json,
/// else a timestamp suffix (older tarballs).
fn read_slot_id(tmpdir: &Path, version: &str) -> String {
    let sha7 = fs::read(tmpdir.join("BUILD.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("sha").and_then(|s| s.as_str()).map(|s| s[..s.len().min(7)].to_string()));
    match sha7 {
        Some(sha) => format!("{version}-{sha}"),
        None => format!("{version}-{}", chrono_free_timestamp()),
    }
}

/// UTC timestamp without pulling chrono into the installer: seconds since
/// epoch is unique enough for a slot suffix.
fn chrono_free_timestamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

/// Atomically point `share/current` at `slot` (tmp symlink + rename — rename
/// on one filesystem is atomic, so `current` always resolves to a complete
/// release).
fn atomic_flip(share: &Path, slot: &Path) -> Result<()> {
    let tmp = share.join(".current.tmp");
    let _ = fs::remove_file(&tmp);
    std::os::unix::fs::symlink(slot, &tmp).with_context(|| format!("symlink {}", tmp.display()))?;
    fs::rename(&tmp, share.join("current")).context("flipping current")?;
    Ok(())
}

/// Replace whatever exists at `link` (file, dir, or old symlink) with a
/// symlink to `target`. The dir case is the one-time adoption of a pre-slot
/// install, whose web/actions were real directories.
///
/// That dir case used to be `remove_dir_all` — a recursive delete of whatever
/// the pre-slot install had there. Correct for a tree the installer owns
/// outright, catastrophic once anything else lives inside it: chat-authored
/// skills land in its `user/`, so adopting the slot layout would have
/// silently deleted every skill the user had written, along with its view
/// HTML and schema. The result discarded (`let _ =`), so a partial failure
/// wasn't even reported.
///
/// Now it renames the directory aside and says so. The update still proceeds,
/// nothing is lost, and the operator has a recoverable copy. That does not
/// make it correct to keep user state under a versioned prefix — it makes the
/// blast radius survivable while that gets fixed properly.
fn force_symlink(target: &Path, link: &Path) -> Result<()> {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent)?;
    }
    if link.is_symlink() || link.is_file() {
        fs::remove_file(link)
            .with_context(|| format!("removing {}", link.display()))?;
    } else if link.is_dir() {
        let aside = preserved_path(link);
        fs::rename(link, &aside).with_context(|| {
            format!(
                "preserving existing directory {} as {}",
                link.display(),
                aside.display()
            )
        })?;
        ui::warn(&format!(
            "{} was a real directory — moved to {} (contents preserved)",
            link.display(),
            aside.display()
        ));
    }
    std::os::unix::fs::symlink(target, link)
        .with_context(|| format!("symlink {} -> {}", link.display(), target.display()))?;
    Ok(())
}

/// A non-colliding sibling path to park a displaced directory at. Suffixes
/// with a counter rather than a timestamp so repeated runs stay deterministic
/// and an operator can see the order things were displaced in.
fn preserved_path(link: &Path) -> std::path::PathBuf {
    let base = format!("{}.preserved", link.display());
    let first = std::path::PathBuf::from(&base);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| std::path::PathBuf::from(format!("{base}.{n}")))
        .find(|p| !p.exists())
        .expect("an unused .preserved suffix exists")
}

/// Delete release slots beyond the newest `keep` (never the one `current`
/// points at). Best-effort.
fn prune_slots(share: &Path, keep: usize) {
    let current = fs::read_link(share.join("current"))
        .ok()
        .and_then(|t| if t.is_absolute() { t.canonicalize().ok() } else { share.join(t).canonicalize().ok() });
    let mut slots: Vec<(std::time::SystemTime, std::path::PathBuf)> =
        fs::read_dir(share.join("releases"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                Some((e.metadata().ok()?.modified().ok()?, e.path().canonicalize().ok()?))
            })
            .collect();
    slots.sort_by(|a, b| b.0.cmp(&a.0));
    let mut kept = 0usize;
    for (_, slot) in slots {
        let is_current = current.as_ref().map(|c| c == &slot).unwrap_or(false);
        if is_current || kept < keep {
            if !is_current {
                kept += 1;
            }
            continue;
        }
        let _ = fs::remove_dir_all(&slot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_artifacts_names_its_release() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>().into_iter();
        let folder = names(&[
            "virtues-v0.1.9-aarch64-darwin.tar.gz",
            "virtues-v0.1.9-aarch64-darwin.tar.gz.sha256",
            "virtues-installer-v0.1.9-aarch64-darwin",
            "virtues-postgres-18-aarch64-darwin.tar.gz",
        ]);
        assert_eq!(tag_in_folder(folder, "aarch64", "darwin").unwrap(), "v0.1.9");

        let none = names(&["virtues-postgres-18-aarch64-darwin.tar.gz"]);
        assert!(tag_in_folder(none, "aarch64", "darwin").unwrap_err().contains("no virtues-<tag>-aarch64-darwin"));

        let two = names(&["virtues-v0.1.8-aarch64-darwin.tar.gz", "virtues-v0.1.9-aarch64-darwin.tar.gz"]);
        assert!(tag_in_folder(two, "aarch64", "darwin").unwrap_err().contains("v0.1.8, v0.1.9"));

        let linux = names(&["virtues-v0.1.9-x86_64-linux.tar.gz"]);
        assert!(tag_in_folder(linux, "aarch64", "darwin").is_err());
    }

    /// Assets from a folder are checked against their sidecars like a
    /// download, and a wrong or missing checksum refuses.
    #[tokio::test]
    async fn assets_from_a_folder_are_checksummed() {
        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = InstallConfig::at(
            &<crate::platform::macos::MacOs as crate::platform::Platform>::LAYOUT,
            tmp.path().join("prefix"),
            tmp.path().join("state"),
        );
        cfg.artifacts_dir = Some(tmp.path().to_path_buf());
        let name = "virtues-postgres-18-aarch64-darwin.tar.gz";
        fs::write(tmp.path().join(name), b"archive").unwrap();

        let missing = fetch_release_asset(&cfg, "v0.1.9", name).await.unwrap_err();
        assert!(format!("{missing:#}").contains(".sha256"), "{missing:#}");

        fs::write(tmp.path().join(format!("{name}.sha256")), format!("{}  {name}\n", sha256_hex(b"archive"))).unwrap();
        assert_eq!(fetch_release_asset(&cfg, "v0.1.9", name).await.unwrap(), b"archive");

        fs::write(tmp.path().join(format!("{name}.sha256")), format!("{}  {name}\n", sha256_hex(b"other"))).unwrap();
        assert!(fetch_release_asset(&cfg, "v0.1.9", name).await.unwrap_err().to_string().contains("mismatch"));
    }

    fn release(tag: &str, prerelease: bool, published: &str, assets: &[&str]) -> serde_json::Value {
        let assets: Vec<_> = assets
            .iter()
            .map(|n| serde_json::json!({
                "name": n,
                "size": 1,
                "digest": "sha256:00",
                "browser_download_url": format!("https://github.com/virtues-os/virtues/releases/download/{tag}/{n}"),
            }))
            .collect();
        serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": prerelease, "published_at": published,
            "commit_sha": "abcdef0123456789abcdef0123456789abcdef01", "assets": assets,
        })
    }

    fn index(releases: Vec<serde_json::Value>) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schema": 1, "repo": "virtues-os/virtues", "fetched_at": "2030-01-05T00:00:00Z", "releases": releases,
        }))
        .unwrap()
    }

    #[test]
    fn latest_is_the_newest_stable_box_release_with_this_machines_server() {
        let rels = releases_from_index(
            200,
            &index(vec![
                release("v0.4.0-staging.1", true, "2030-01-05T00:00:00Z", &["virtues-v0.4.0-staging.1-x86_64-linux.tar.gz"]),
                release("mac-v0.4.0", false, "2030-01-04T00:00:00Z", &["virtues-mac-v0.4.0-x86_64-linux.tar.gz"]),
                release("v0.3.0", false, "2030-01-03T00:00:00Z", &["virtues-v0.3.0-x86_64-linux.tar.gz"]),
                release("v0.2.0", false, "2030-01-02T00:00:00Z", &[
                    "virtues-v0.2.0-x86_64-linux.tar.gz",
                    "virtues-v0.2.0-aarch64-darwin.tar.gz",
                ]),
                release("models-1", true, "2029-06-01T00:00:00Z", &["model.gguf"]),
            ]),
            "virtues-os/virtues",
        )
        .unwrap();
        assert_eq!(newest_stable_server_tag(&rels, "x86_64", "linux").as_deref(), Some("v0.3.0"));
        // v0.3.0 shipped without its macOS server, so a Mac gets v0.2.0.
        assert_eq!(newest_stable_server_tag(&rels, "aarch64", "darwin").as_deref(), Some("v0.2.0"));
        assert_eq!(newest_stable_server_tag(&rels, "aarch64", "linux"), None);
        // GitHub's own list out of order: published_at decides.
        let mut swapped = rels.clone();
        swapped.swap(2, 3);
        assert_eq!(newest_stable_server_tag(&swapped, "x86_64", "linux").as_deref(), Some("v0.3.0"));
    }

    #[test]
    fn an_unusable_index_sends_the_installer_to_github() {
        let good = index(vec![release("v0.3.0", false, "2030-01-03T00:00:00Z", &["a.tar.gz"])]);
        assert!(releases_from_index(200, &good, "virtues-os/virtues").is_ok());
        assert!(releases_from_index(503, br#"{"error":"x"}"#, "virtues-os/virtues").is_err());
        assert!(releases_from_index(200, b"<html></html>", "virtues-os/virtues").is_err());
        // An installer pointed at a fork does not read this repo's index.
        assert!(releases_from_index(200, &good, "someone/virtues").is_err());
        let mut v: serde_json::Value = serde_json::from_slice(&good).unwrap();
        v["schema"] = serde_json::json!(2);
        assert!(releases_from_index(200, &serde_json::to_vec(&v).unwrap(), "virtues-os/virtues").is_err());
    }

    #[test]
    fn an_index_with_an_asset_from_elsewhere_is_refused() {
        let mut r = release("v0.3.0", false, "2030-01-03T00:00:00Z", &["virtues-v0.3.0-x86_64-linux.tar.gz"]);
        r["assets"][0]["browser_download_url"] = serde_json::json!("https://example.com/virtues-v0.3.0-x86_64-linux.tar.gz");
        assert!(releases_from_index(200, &index(vec![r]), "virtues-os/virtues").is_err());
    }

    /// The name release-server.yml uploads, which `download_binary` fetches.
    #[test]
    fn tarball_names_follow_the_release_workflow() {
        assert_eq!(tarball_name("v0.1.5", "x86_64", "linux"), "virtues-v0.1.5-x86_64-linux.tar.gz");
        assert_eq!(tarball_name("edge", "aarch64", "darwin"), "virtues-edge-aarch64-darwin.tar.gz");
    }

    /// The regression that matters: adopting the slot layout must not destroy
    /// a pre-slot skills directory, because chat-authored skills lived in
    /// its `user/`. Before the fix this was `remove_dir_all` and the file
    /// below was simply gone.
    #[test]
    fn force_symlink_preserves_an_existing_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let link = tmp.path().join("skills");
        let authored = link.join("user").join("garden_log");
        fs::create_dir_all(&authored).unwrap();
        fs::write(authored.join("manifest.toml"), b"name = \"Garden Log\"").unwrap();

        let target = tmp.path().join("releases/slot-1/skills");
        fs::create_dir_all(&target).unwrap();

        force_symlink(&target, &link).unwrap();

        assert!(link.is_symlink(), "link should now be a symlink");
        let preserved = tmp.path().join("skills.preserved");
        assert_eq!(
            fs::read_to_string(preserved.join("user/garden_log/manifest.toml")).unwrap(),
            "name = \"Garden Log\"",
            "an authored skill must survive the flip"
        );
    }

    /// A second adoption must not clobber the first rescue.
    #[test]
    fn preserved_path_does_not_collide() {
        let tmp = tempfile::tempdir().unwrap();
        let link = tmp.path().join("skills");

        fs::create_dir_all(&link).unwrap();
        assert_eq!(preserved_path(&link), tmp.path().join("skills.preserved"));

        fs::create_dir_all(tmp.path().join("skills.preserved")).unwrap();
        assert_eq!(preserved_path(&link), tmp.path().join("skills.preserved.2"));
    }

    /// Replacing an existing symlink stays a plain swap — no stray
    /// `.preserved` clutter on every routine update.
    #[test]
    fn force_symlink_replaces_a_symlink_without_preserving() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        let link = tmp.path().join("skills");

        force_symlink(&old, &link).unwrap();
        force_symlink(&new, &link).unwrap();

        assert_eq!(fs::read_link(&link).unwrap(), new);
        assert!(!tmp.path().join("skills.preserved").exists());
    }
}
