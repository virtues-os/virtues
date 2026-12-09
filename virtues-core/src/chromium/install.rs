//! The Chromium build the server's browser runs: Chrome for Testing, one
//! pinned version, downloaded from Google's own storage and checked against
//! the size and sha256 recorded here.
//!
//! It is fetched the first time the browser is needed on a server that can
//! run it (`super::can_run`), into the state root, and never updated in
//! place: a new version is a change to [`VERSION`] and the two hashes, which
//! ships in a release like any other code. A folder per version means an
//! upgrade downloads the new one beside the old and the old is removed once
//! the new one is unpacked.
//!
//! Kernel's open-source agent browser image (`kernel/kernel-images`) ships the
//! same build the same way. Its "for automated testing" bar sits above the
//! page in a window, and the browser runs in kiosk mode, which has none.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use anyhow::{bail, Context, Result};

/// The pinned Chrome for Testing version.
pub const VERSION: &str = "159.0.8154.59";

/// One platform's download: Google's name for it and the zip's size and hash.
struct Build {
    platform: &'static str,
    bytes: u64,
    sha256: &'static str,
}

const LINUX_ARM64: Build = Build {
    platform: "linux-arm64",
    bytes: 207_208_211,
    sha256: "fe56e982b4c76a71884a0ebc624ad8c0e47a8b64675bca90e588036adfac3fe9",
};

const LINUX_X64: Build = Build {
    platform: "linux64",
    bytes: 208_943_154,
    sha256: "90a50ae501264dcba9ebacf3986475a8ca4fc42c455d06e431da85bea4cca423",
};

/// This machine's build, or `None` where none is pinned.
fn build() -> Option<&'static Build> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    match std::env::consts::ARCH {
        "aarch64" => Some(&LINUX_ARM64),
        "x86_64" => Some(&LINUX_X64),
        _ => None,
    }
}

/// The folder all versions live under.
pub fn root() -> PathBuf {
    crate::paths::state_path("VIRTUES_BROWSER_DIR", "browser")
}

/// The unpacked build of [`VERSION`]: the folder that holds `chrome`.
pub fn dir() -> Option<PathBuf> {
    let b = build()?;
    Some(root().join(format!("chrome-{VERSION}")).join(format!("chrome-{}", b.platform)))
}

/// Whether [`VERSION`] is unpacked and ready.
pub fn installed() -> bool {
    dir().is_some_and(|d| d.join("chrome").is_file())
}

/// Download and unpack [`VERSION`] unless it is already there. Concurrent
/// callers share one download.
pub async fn ensure() -> Result<PathBuf> {
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _held = LOCK.lock().await;
    let Some(b) = build() else { bail!("no Chromium build is pinned for this machine") };
    let dir = dir().context("no Chromium build is pinned for this machine")?;
    if dir.join("chrome").is_file() {
        return Ok(dir);
    }
    let root = root();
    tokio::fs::create_dir_all(&root).await.with_context(|| format!("could not create {}", root.display()))?;
    let url = format!("https://storage.googleapis.com/chrome-for-testing-public/{VERSION}/{p}/chrome-{p}.zip", p = b.platform);
    let zip = root.join(format!("chrome-{VERSION}-{}.zip", b.platform));
    let tmp = root.join(format!("chrome-{VERSION}-{}.zip.part", b.platform));
    let http = crate::http_client::base_builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(3600))
        .build()
        .context("browser download client")?;
    let expected = crate::downloads::Expected { bytes: b.bytes, sha256: b.sha256, what: "browser" };
    tracing::info!(version = VERSION, platform = b.platform, "browser: downloading Chromium");
    crate::downloads::verified(&http, &url, None, &tmp, &zip, &expected, None::<&AtomicU64>).await?;

    let version_dir = root.join(format!("chrome-{VERSION}"));
    let staging = root.join(format!("chrome-{VERSION}.staging"));
    let (zip_path, staging_path) = (zip.clone(), staging.clone());
    tokio::task::spawn_blocking(move || unpack(&zip_path, &staging_path)).await??;
    let _ = tokio::fs::remove_dir_all(&version_dir).await;
    tokio::fs::rename(&staging, &version_dir).await?;
    let _ = tokio::fs::remove_file(&zip).await;
    remove_other_versions(&root, &version_dir).await;
    tracing::info!(version = VERSION, "browser: Chromium is ready");
    Ok(dir)
}

/// Unpack `zip` into a fresh `staging` folder. Entries keep their execute
/// bits; a link, or a name that would land outside `staging`, refuses the
/// whole archive.
fn unpack(zip: &Path, staging: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::remove_dir_all(staging);
    std::fs::create_dir_all(staging)?;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip)?).context("the browser download is not a zip")?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(name) = entry.enclosed_name() else { bail!("the browser archive names a path outside its folder") };
        let mode = entry.unix_mode().unwrap_or(0o644);
        if mode & 0o170000 == 0o120000 {
            bail!("the browser archive holds a link, which it should not");
        }
        let out = staging.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut file)?;
        // Readable by everyone: the browser's unit runs as a throwaway user.
        let perms = if mode & 0o111 != 0 { 0o755 } else { 0o644 };
        std::fs::set_permissions(&out, std::fs::Permissions::from_mode(perms))?;
    }
    Ok(())
}

/// Remove every unpacked version but `keep`, and any download left half way.
async fn remove_other_versions(root: &Path, keep: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(root).await else { return };
    while let Ok(Some(e)) = entries.next_entry().await {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if path == keep || !name.starts_with("chrome-") {
            continue;
        }
        let gone = if path.is_dir() { tokio::fs::remove_dir_all(&path).await } else { tokio::fs::remove_file(&path).await };
        if let Err(err) = gone {
            tracing::warn!(error = %err, path = %path.display(), "browser: could not remove an old Chromium");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(entries: &[(&str, u32, &[u8])]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut w = zip::ZipWriter::new(file.reopen().unwrap());
        for (name, mode, body) in entries {
            let opts = zip::write::SimpleFileOptions::default().unix_permissions(*mode);
            w.start_file(*name, opts).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
        file
    }

    #[test]
    fn unpacking_keeps_execute_bits() {
        use std::os::unix::fs::PermissionsExt;
        let z = zip_with(&[("chrome-x/chrome", 0o755, b"bin"), ("chrome-x/ABOUT", 0o644, b"text")]);
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("s");
        unpack(z.path(), &staging).unwrap();
        let mode = std::fs::metadata(staging.join("chrome-x/chrome")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        let mode = std::fs::metadata(staging.join("chrome-x/ABOUT")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
    }

    #[test]
    fn a_name_outside_the_folder_refuses_the_archive() {
        let z = zip_with(&[("../escape", 0o644, b"x")]);
        let dir = tempfile::tempdir().unwrap();
        assert!(unpack(z.path(), &dir.path().join("s")).is_err());
    }
}
