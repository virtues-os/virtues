//! Which release channel this box follows.
//!
//! One line in the state root. Not the database, because `virtues upgrade` has
//! to work when the database is unhealthy — which is half the reason anyone
//! upgrades. Not `/etc/virtues/virtues.env` either: the server runs as
//! `virtues` and can't write that without root, and `sudo virtues upgrade`
//! doesn't inherit the systemd EnvironmentFile anyway (see the hand-rolled
//! loader in `upgrade.rs`).
//!
//! Resolution order for a target tag is `--version` > `--pre` > stored channel
//! > stable, so `--pre` stays a one-off override and nothing that worked before
//! changes behaviour.

use std::fmt;
use std::fs;
use std::path::PathBuf;

fn channel_path() -> PathBuf {
    crate::paths::data_dir().join("channel")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Channel {
    /// Stable `vX.Y.Z` releases. What a box should be on unless asked otherwise.
    #[default]
    Stable,
    /// Newest prerelease — the staging/edge line. Explicit opt-in.
    Prerelease,
}

impl Channel {
    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Prerelease => "prerelease",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "stable" => Some(Channel::Stable),
            // `edge` and `nightly` are what people actually type for this.
            "prerelease" | "pre" | "edge" | "nightly" => Some(Channel::Prerelease),
            _ => None,
        }
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The stored channel, or Stable. An unreadable or unrecognised file reads as
/// Stable rather than failing: a box with a corrupt channel file should still
/// upgrade, and the conservative direction is the released one.
pub fn current() -> Channel {
    fs::read_to_string(channel_path())
        .ok()
        .and_then(|s| Channel::parse(&s))
        .unwrap_or_default()
}

/// Persist the channel. Requires write access to the state root.
pub fn set(channel: Channel) -> Result<(), crate::Error> {
    set_at(&channel_path(), channel)
}

/// Write the channel to `path` as a new file renamed into place. Root may
/// run this (`sudo virtues channel pre`) in the state root, which the
/// service user writes in. Writing to the name itself would follow a link
/// put there and overwrite what it points at. A new file can't be a link,
/// and the rename replaces a link instead of following it.
fn set_at(path: &std::path::Path, channel: Channel) -> Result<(), crate::Error> {
    use std::io::Write;
    use std::os::unix::fs::MetadataExt;
    let dir = path.parent().ok_or_else(|| crate::Error::Other(format!("{} has no folder", path.display())))?;
    fs::create_dir_all(dir).map_err(|e| crate::Error::Other(format!("create {}: {e}", dir.display())))?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let written = (|| -> std::io::Result<()> {
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        out.write_all(format!("{channel}\n").as_bytes())?;
        // The folder's owner keeps the file, so the service user can still
        // change the channel after root has.
        let owner = fs::metadata(dir)?;
        if owner.uid() != out.metadata()?.uid() {
            std::os::unix::fs::fchown(&out, Some(owner.uid()), Some(owner.gid()))?;
        }
        fs::rename(&tmp, path)
    })();
    written.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        crate::Error::Other(format!("write {}: {e}", path.display()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_channel_is_never_written_through_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        fs::write(&target, "keep").unwrap();
        let path = dir.path().join("state").join("channel");
        fs::create_dir(dir.path().join("state")).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();

        set_at(&path, Channel::Prerelease).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
        assert!(!path.is_symlink());
        assert_eq!(Channel::parse(&fs::read_to_string(&path).unwrap()), Some(Channel::Prerelease));

        set_at(&path, Channel::Stable).unwrap();
        assert_eq!(Channel::parse(&fs::read_to_string(&path).unwrap()), Some(Channel::Stable));
        let names: Vec<_> = fs::read_dir(dir.path().join("state")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names.len(), 1, "no temp file left: {names:?}");
    }
}
