//! The Chrome build the server's browser runs: Google Chrome stable, the
//! package Google publishes for Debian and Ubuntu, unpacked into the state
//! root. It is the browser most people use, so a page sees an ordinary Chrome.
//!
//! Google's repository holds only the current version of each package, so a
//! version pinned here would stop downloading at Google's next update.
//! Instead the server reads the repository the way apt does: the index
//! (`InRelease`) is checked with `gpgv` against Google's signing key, kept
//! beside this file, and that index fixes the hash of the package list, which
//! fixes the hash and size of the package. Nothing is installed with apt and
//! nothing needs root.
//!
//! The first browser call downloads the current version. After that, a start
//! looks for a newer one at most once a day and downloads it in the
//! background; the next start uses it, and removes the older folder then,
//! when no browser has it open.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

/// Google's repository for Chrome on Debian and Ubuntu.
const REPO: &str = "https://dl.google.com/linux/chrome/deb";

/// The package.
const PACKAGE: &str = "google-chrome-stable";

/// Google's Linux package signing key, as published at
/// dl.google.com/linux/linux_signing_key.pub.
const SIGNING_KEY: &str = include_str!("google-linux-signing-key.asc");

/// Where a version folder keeps Chrome, as the package lays it out.
const INSIDE_PACKAGE: &str = "opt/google/chrome";

/// How often a start looks for a newer version.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Google's name for this machine's architecture, or `None` where Google
/// publishes no Chrome.
fn arch() -> Option<&'static str> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    match std::env::consts::ARCH {
        "aarch64" => Some("arm64"),
        "x86_64" => Some("amd64"),
        _ => None,
    }
}

/// Whether Google publishes Chrome for this machine.
pub fn supported() -> bool {
    arch().is_some()
}

/// The folder all versions live under.
pub fn root() -> PathBuf {
    crate::paths::state_path("VIRTUES_BROWSER_DIR", "browser")
}

/// The newest unpacked version: its version and the folder that holds
/// `chrome`.
fn newest() -> Option<(Version, PathBuf)> {
    if !supported() {
        return None;
    }
    std::fs::read_dir(root())
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let v = Version::parse(name.strip_prefix("chrome-")?)?;
            let dir = e.path().join(INSIDE_PACKAGE);
            dir.join("chrome").is_file().then_some((v, dir))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
}

/// The newest unpacked version's folder, the one that holds `chrome`.
pub fn dir() -> Option<PathBuf> {
    newest().map(|(_, d)| d)
}

/// The version a start uses, for the log.
pub fn version() -> String {
    newest().map(|(v, _)| v.to_string()).unwrap_or_default()
}

/// Whether a version is unpacked and ready.
pub fn installed() -> bool {
    newest().is_some()
}

/// A background download is under way.
static UPDATING: AtomicBool = AtomicBool::new(false);

/// The folder of the version to start, downloading the current one first
/// when none is unpacked. Called before the browser starts: it removes the
/// older versions then, and looks for a newer one in the background when the
/// last look was a day ago.
pub async fn ensure() -> Result<PathBuf> {
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _held = LOCK.lock().await;
    if !supported() {
        bail!("Google publishes no Chrome for this machine");
    }
    if let Some((v, dir)) = newest() {
        remove_other_versions(&root(), &v).await;
        if checked_long_ago() {
            tokio::spawn(async {
                if UPDATING.swap(true, Ordering::SeqCst) {
                    return;
                }
                if let Err(e) = update().await {
                    tracing::warn!(error = %e, "browser: could not look for a newer Chrome; the next start tries again");
                }
                UPDATING.store(false, Ordering::SeqCst);
            });
        }
        return Ok(dir);
    }
    UPDATING.store(true, Ordering::SeqCst);
    let got = update().await;
    UPDATING.store(false, Ordering::SeqCst);
    got?;
    dir().context("Chrome was downloaded but its folder is missing")
}

/// Download the current version unless it is already unpacked.
async fn update() -> Result<()> {
    let http = crate::http_client::base_builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(3600))
        .build()
        .context("browser download client")?;
    let current = current(&http).await?;
    mark_checked();
    if newest().is_some_and(|(v, _)| v >= current.version) {
        return Ok(());
    }
    download(&http, &current).await
}

/// The current package, as Google's signed index describes it.
#[derive(Debug, PartialEq)]
struct Package {
    version: Version,
    path: String,
    bytes: u64,
    sha256: String,
}

/// Read the index, check its signature, then the package list against the
/// index, and answer the package's entry.
async fn current(http: &reqwest::Client) -> Result<Package> {
    let arch = arch().context("Google publishes no Chrome for this machine")?;
    let signed = get(http, &format!("{REPO}/dists/stable/InRelease")).await?;
    let release = tokio::task::spawn_blocking(move || verify_signature(&signed)).await??;
    let list_path = format!("main/binary-{arch}/Packages");
    let (list_bytes, list_sha) =
        release_entry(&release, &list_path).with_context(|| format!("Google's index does not list {list_path}"))?;
    let list = get(http, &format!("{REPO}/dists/stable/{list_path}")).await?;
    if list.len() as u64 != list_bytes || hex::encode(Sha256::digest(&list)) != list_sha {
        bail!("Google's package list does not match its signed index");
    }
    package_entry(&String::from_utf8_lossy(&list)).with_context(|| format!("Google's package list has no {PACKAGE}"))
}

async fn get(http: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let r = http.get(url).send().await.with_context(|| format!("could not reach {url}"))?;
    if !r.status().is_success() {
        bail!("{url} answered {}", r.status());
    }
    Ok(r.bytes().await?.to_vec())
}

/// Check `signed` (an `InRelease`) with `gpgv` against [`SIGNING_KEY`] and
/// answer the text the signature covers, as gpgv wrote it out.
fn verify_signature(signed: &[u8]) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let keyring = dir.path().join("google.gpg");
    std::fs::write(&keyring, dearmor(SIGNING_KEY).context("the Google signing key kept here is unreadable")?)?;
    let input = dir.path().join("InRelease");
    std::fs::write(&input, signed)?;
    let output = dir.path().join("Release");
    let run = std::process::Command::new("gpgv")
        .arg("--keyring")
        .arg(&keyring)
        .arg("--output")
        .arg(&output)
        .arg(&input)
        .output()
        .context("could not run gpgv, which checks Google's signature")?;
    if !run.status.success() {
        let said = String::from_utf8_lossy(&run.stderr);
        bail!("Google's index failed its signature check: {}", said.lines().last().unwrap_or("no message"));
    }
    Ok(std::fs::read_to_string(&output)?)
}

/// An ASCII-armored key block as the binary keyring gpgv reads.
fn dearmor(armored: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let body = armored.split("-----BEGIN PGP PUBLIC KEY BLOCK-----").nth(1)?.split("-----END PGP PUBLIC KEY BLOCK-----").next()?;
    // Headers end at the first blank line; the line starting `=` is the
    // checksum.
    let data: String = body
        .split_once("\n\n")
        .map_or(body, |(_, rest)| rest)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('='))
        .collect();
    base64::engine::general_purpose::STANDARD.decode(data).ok()
}

/// The size and sha256 a Release file's `SHA256:` section gives `path`.
fn release_entry(release: &str, path: &str) -> Option<(u64, String)> {
    let section = release.split("\nSHA256:").nth(1)?;
    section.lines().skip(1).take_while(|l| l.starts_with(' ')).find_map(|l| {
        let mut f = l.split_whitespace();
        let (sha, bytes, name) = (f.next()?, f.next()?, f.next()?);
        (name == path).then(|| Some((bytes.parse().ok()?, sha.to_ascii_lowercase())))?
    })
}

/// The [`PACKAGE`] stanza of a package list.
fn package_entry(list: &str) -> Option<Package> {
    let stanza = list.split("\n\n").find(|s| s.lines().any(|l| l == format!("Package: {PACKAGE}")))?;
    let field = |k: &str| stanza.lines().find_map(|l| l.strip_prefix(&format!("{k}: "))).map(str::trim);
    Some(Package {
        version: Version::parse(field("Version")?)?,
        path: field("Filename")?.to_string(),
        bytes: field("Size")?.parse().ok()?,
        sha256: field("SHA256")?.to_ascii_lowercase(),
    })
}

/// Download `pkg`, check it, and unpack Chrome from it into its folder.
async fn download(http: &reqwest::Client, pkg: &Package) -> Result<()> {
    let root = root();
    tokio::fs::create_dir_all(&root).await.with_context(|| format!("could not create {}", root.display()))?;
    let deb = root.join(format!("chrome-{}.deb", pkg.version));
    let tmp = root.join(format!("chrome-{}.deb.part", pkg.version));
    let expected = crate::downloads::Expected { bytes: pkg.bytes, sha256: &pkg.sha256, what: "browser" };
    tracing::info!(version = %pkg.version, "browser: downloading Chrome");
    crate::downloads::verified(http, &format!("{REPO}/{}", pkg.path), None, &tmp, &deb, &expected, None::<&AtomicU64>).await?;

    let version_dir = root.join(format!("chrome-{}", pkg.version));
    let staging = root.join(format!("chrome-{}.staging", pkg.version));
    let (deb_path, staging_path) = (deb.clone(), staging.clone());
    tokio::task::spawn_blocking(move || unpack(&deb_path, &staging_path)).await??;
    let _ = tokio::fs::remove_dir_all(&version_dir).await;
    tokio::fs::rename(&staging, &version_dir).await?;
    let _ = tokio::fs::remove_file(&deb).await;
    tracing::info!(version = %pkg.version, "browser: Chrome is ready");
    Ok(())
}

/// Unpack `deb` into a fresh `staging` folder and keep only Chrome's own
/// folder: the package's cron job, desktop entry and menu files are for an
/// installed Chrome. Every file is left readable by everyone, since the
/// browser's unit runs as a throwaway user, and none keeps a setuid bit.
fn unpack(deb: &Path, staging: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::remove_dir_all(staging);
    std::fs::create_dir_all(staging)?;
    let out = std::process::Command::new("dpkg-deb")
        .arg("-x")
        .arg(deb)
        .arg(staging)
        .output()
        .context("could not run dpkg-deb to unpack Chrome")?;
    if !out.status.success() {
        bail!("dpkg-deb could not unpack Chrome: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    if !staging.join(INSIDE_PACKAGE).join("chrome").is_file() {
        bail!("the Chrome package has no {INSIDE_PACKAGE}/chrome");
    }
    for entry in std::fs::read_dir(staging)?.flatten() {
        if entry.file_name() != "opt" {
            let p = entry.path();
            if p.is_dir() { std::fs::remove_dir_all(&p)? } else { std::fs::remove_file(&p)? }
        }
    }
    let mut stack = vec![staging.to_path_buf()];
    while let Some(p) = stack.pop() {
        let meta = std::fs::symlink_metadata(&p)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let mode = meta.permissions().mode();
        let perms = if meta.is_dir() || mode & 0o111 != 0 { 0o755 } else { 0o644 };
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(perms))?;
        if meta.is_dir() {
            stack.extend(std::fs::read_dir(&p)?.flatten().map(|e| e.path()));
        }
    }
    Ok(())
}

/// Remove every version but `keep`, and any download left half way unless
/// one is under way.
async fn remove_other_versions(root: &Path, keep: &Version) {
    let Ok(mut entries) = tokio::fs::read_dir(root).await else { return };
    let updating = UPDATING.load(Ordering::SeqCst);
    while let Ok(Some(e)) = entries.next_entry().await {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let Some(rest) = name.strip_prefix("chrome-") else { continue };
        match Version::parse(rest) {
            Some(v) if v == *keep => continue,
            // Unpacked a moment ago by a download this start did not wait
            // for. A folder of that name without Chrome in it is the
            // Chrome for Testing build servers ran before, and goes.
            Some(v) if v > *keep && path.join(INSIDE_PACKAGE).join("chrome").is_file() => continue,
            None if updating => continue,
            _ => {}
        }
        let gone = if path.is_dir() { tokio::fs::remove_dir_all(&path).await } else { tokio::fs::remove_file(&path).await };
        if let Err(err) = gone {
            tracing::warn!(error = %err, path = %path.display(), "browser: could not remove an old Chrome");
        }
    }
}

fn checked_at() -> PathBuf {
    root().join("checked")
}

fn checked_long_ago() -> bool {
    std::fs::metadata(checked_at())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|age| age >= CHECK_EVERY)
}

fn mark_checked() {
    if let Err(e) = std::fs::write(checked_at(), b"") {
        tracing::warn!(error = %e, "browser: could not note when Chrome's version was checked");
    }
}

/// A Chrome version, `159.0.8154.58`. A Debian revision (`-1`) is dropped.
/// Only whole folder names parse, so a `.deb` or `.staging` is not one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Version(Vec<u32>);

impl Version {
    fn parse(s: &str) -> Option<Version> {
        let s = s.split_once('-').map_or(s, |(v, _)| v);
        let parts: Option<Vec<u32>> = s.split('.').map(|p| p.parse().ok()).collect();
        parts.filter(|p| p.len() == 4).map(Version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self.0.iter().map(u32::to_string).collect();
        f.write_str(&parts.join("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number_and_only_folder_names_parse() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("159.0.8154.58-1") < v("159.0.8154.100"));
        assert!(v("160.0.1.0") > v("159.9.9999.9"));
        assert_eq!(v("159.0.8154.58-1").to_string(), "159.0.8154.58");
        assert_eq!(Version::parse("159.0.8154.58.deb"), None);
        assert_eq!(Version::parse("159.0.8154.58.staging"), None);
        assert_eq!(Version::parse("159.0.8154"), None);
    }

    #[test]
    fn the_index_gives_the_package_lists_hash() {
        let release = "Origin: Google LLC\nSuite: stable\nMD5Sum:\n 00 1 main/binary-arm64/Packages\nSHA256:\n \
                       AB12 6789 main/binary-amd64/Packages\n cd34 1234 main/binary-arm64/Packages\n";
        assert_eq!(release_entry(release, "main/binary-arm64/Packages"), Some((1234, "cd34".into())));
        assert_eq!(release_entry(release, "main/binary-amd64/Packages"), Some((6789, "ab12".into())));
        assert_eq!(release_entry(release, "main/binary-riscv/Packages"), None);
    }

    #[test]
    fn the_package_list_gives_stables_entry() {
        let list = "Package: google-chrome-beta\nVersion: 160.0.1.0-1\nFilename: pool/b.deb\nSize: 1\nSHA256: aa\n\n\
                    Package: google-chrome-stable\nVersion: 159.0.8154.58-1\nArchitecture: arm64\n\
                    Filename: pool/main/g/google-chrome-stable/google-chrome-stable_159.0.8154.58-1_arm64.deb\n\
                    Size: 141612004\nSHA256: 389039A6\n";
        let p = package_entry(list).unwrap();
        assert_eq!(p.version, Version::parse("159.0.8154.58").unwrap());
        assert_eq!(p.path, "pool/main/g/google-chrome-stable/google-chrome-stable_159.0.8154.58-1_arm64.deb");
        assert_eq!((p.bytes, p.sha256.as_str()), (141_612_004, "389039a6"));
    }

    #[test]
    fn the_kept_key_reads_as_a_keyring() {
        let key = dearmor(SIGNING_KEY).unwrap();
        // An OpenPGP public-key packet, new or old format.
        assert!(key[0] == 0x99 || key[0] == 0xc6, "first byte {:#x}", key[0]);
        assert!(key.len() > 4000);
    }
}
