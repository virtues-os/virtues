//! The box env file: `KEY=value` lines the installer writes and systemd hands
//! the server as its `EnvironmentFile`.
//!
//! The server reads its environment once, at start. Some settings change while
//! it runs: when a search model change finishes, the indexer promotes the new
//! endpoint in this file, and every process has to follow it without a restart.
//! So settings that can change underneath a running server are read through
//! [`var`], which prefers this file to the process environment. Everything
//! else keeps reading `std::env`.
//!
//! Values are written the way the installer writes them: bare, or double-quoted
//! with `\` and `"` escaped (a prompt prefix has spaces and a `|`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// An env file that could not be read, locked or rewritten. The message
/// names the file and what failed. virtues-core turns it into its own
/// `Error::Other` with the same message.
#[derive(Debug)]
pub struct EnvFileError(String);

impl std::fmt::Display for EnvFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EnvFileError {}

type Result<T> = std::result::Result<T, EnvFileError>;

/// The box env file: `<data dir>/virtues.env`, where the installer wrote it
/// and where the server unit's `EnvironmentFile=` points. The data dir is
/// `paths::data_dir`'s, since an install can put it elsewhere (`DATA_DIR`);
/// `VIRTUES_ENV_FILE` overrides it, for tests.
///
/// This answers "where is the file that holds `VIRTUES_ENCRYPTION_KEY`".
/// Backup archives this file, restore writes it, the CLI loads it at start
/// ([`path_for_startup`]), and the CLI's switch to the service user looks for
/// it ([`installed_path`]). A reader with its own list of paths can disagree
/// with the server about which file holds the key: a backup then archives a
/// file without the key, or a restore writes the key where systemd never
/// reads it.
pub fn path() -> PathBuf {
    resolve(crate::install_manifest::get().as_ref())
}

/// [`path`] without the `VIRTUES_ENV_FILE` and `VIRTUES_DATA_DIR` overrides:
/// where the installer put the file on this machine. For questions about the
/// install itself, such as whether this machine is a box, which a test's
/// override must not answer.
pub fn installed_path() -> PathBuf {
    installed_path_in(crate::install_manifest::get().as_ref())
}

fn installed_path_in(manifest: Option<&crate::install_manifest::InstallManifest>) -> PathBuf {
    crate::paths::resolve_data_dir(None, manifest).join(ENV_FILE)
}

/// [`path`], for the CLI's own env load, which runs before anything else.
///
/// The manifest's location can depend on `INSTALL_PREFIX`, and a command run
/// from a shell only learns that from this file. `install_manifest::get`
/// caches its first answer for the life of the process, so asking it this
/// early would fix the manifest as absent on a prefixed install. This reads
/// the manifest without caching it.
pub fn path_for_startup() -> PathBuf {
    let manifest = crate::install_manifest::load_trusted(&crate::install_manifest::manifest_path());
    resolve(manifest.as_ref())
}

/// Keys a root process takes only from its own environment, never from the
/// env file, which the service user can write. Each one moves where root
/// reads the install manifest or the state root, or where `virtues upgrade
/// --only` writes shipped files. The state locations
/// (`paths::STATE_LOCATIONS`) are not here: `cli::storage::settle_for_root`
/// replaces each with the manifest's value, and has to see the env file's
/// value to refuse it, or to record it on the first root upgrade.
pub const ROOT_IGNORES: &[&str] = &[
    "INSTALL_PREFIX",
    "VIRTUES_DATA_DIR",
    "VIRTUES_ENV_FILE",
    "STATIC_DIR",
    "VIRTUES_SKILLS_DIR",
    "VIRTUES_SKILLS_BIN_DIR",
    // A library the process loads.
    "VIRTUES_PDFIUM_PATH",
];

/// Settings without the `VIRTUES_` prefix that a root process takes from the
/// env file.
const ROOT_TAKES: &[&str] = &["DATABASE_URL", "DATABASE_MAX_CONNECTIONS", "ENVIRONMENT", "STORAGE_PATH"];

/// Whether a root process on a Mac takes `key` from the env file. The service
/// user can write that file and can ask root for an update, and a process's
/// environment also decides things that are not Virtues' settings: which
/// certificates TLS trusts (`SSL_CERT_FILE`), which proxy a request goes
/// through (`HTTPS_PROXY`), what the loader adds to a program root starts
/// (`DYLD_INSERT_LIBRARIES`, `LD_PRELOAD`), where libpq connects (`PGHOST`).
/// With those, the service user could hand root a release of its own. So
/// root takes Virtues' own settings and nothing else. A new `VIRTUES_` key
/// that names a path root reads or runs belongs in [`ROOT_IGNORES`].
pub fn root_takes(key: &str) -> bool {
    !ROOT_IGNORES.contains(&key) && (key.starts_with("VIRTUES_") || ROOT_TAKES.contains(&key))
}

/// Put the env file's settings into a root process's environment: the keys
/// [`root_takes`] allows, and only where the environment has no value yet.
pub fn load_for_root(path: &Path) {
    let Some(file) = read(path) else { return };
    for (key, value) in file {
        if root_takes(&key) && std::env::var_os(&key).is_none() {
            std::env::set_var(&key, value);
        }
    }
}

/// The file's name in the data dir.
const ENV_FILE: &str = "virtues.env";

fn resolve(manifest: Option<&crate::install_manifest::InstallManifest>) -> PathBuf {
    resolve_from(std::env::var_os("VIRTUES_ENV_FILE"), std::env::var_os("VIRTUES_DATA_DIR"), manifest)
}

/// The rule itself, with the overrides passed in so a test need not set a
/// process-wide variable.
fn resolve_from(
    explicit: Option<std::ffi::OsString>,
    data_dir: Option<std::ffi::OsString>,
    manifest: Option<&crate::install_manifest::InstallManifest>,
) -> PathBuf {
    if let Some(p) = explicit.filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    crate::paths::resolve_data_dir(data_dir, manifest).join(ENV_FILE)
}

/// Every `KEY=value` in the file, values unquoted. `None` when the file is
/// missing or unreadable, which on a dev machine is the normal case.
pub fn read(path: &Path) -> Option<HashMap<String, String>> {
    Some(parse(&std::fs::read_to_string(path).ok()?))
}

/// Every `KEY=value` in env-file text, values unquoted.
fn parse(contents: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            out.insert(k.trim().to_string(), unquote(v.trim()));
        }
    }
    out
}

/// The variable that holds the box key, the one key that seals every row in
/// `credentials`.
pub const ENCRYPTION_KEY: &str = "VIRTUES_ENCRYPTION_KEY";

/// The box key in an env file at `path`, if the file has a non-empty one.
/// Takes a path because backup and restore also read env files that are not
/// this box's: the copy inside an archive.
pub fn encryption_key(path: &Path) -> Option<String> {
    encryption_key_in(&std::fs::read_to_string(path).ok()?)
}

/// [`encryption_key`] for env-file text the caller has already read.
pub fn encryption_key_in(contents: &str) -> Option<String> {
    parse(contents).remove(ENCRYPTION_KEY).filter(|v| !v.trim().is_empty())
}

/// One key from the file, if the file has it and it's non-empty.
pub fn get(key: &str) -> Option<String> {
    read(&path())?.remove(key).filter(|v| !v.is_empty())
}

/// A setting that can change while the server runs. The box env file wins when
/// it exists, because it is newer than this process's environment; without one
/// (a dev checkout), the process environment is all there is.
///
/// A key the file does NOT have is absent, even if the process environment
/// still carries it: the file dropping a key is how a change removes one.
pub fn var(key: &str) -> Option<String> {
    match read(&path()) {
        Some(mut file) => file.remove(key),
        None => std::env::var(key).ok(),
    }
    .filter(|v| !v.trim().is_empty())
}

fn unquote(v: &str) -> String {
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        let inner = &v[1..v.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else {
                out.push(c);
            }
        }
        out
    } else {
        v.to_string()
    }
}

/// Quote a value for the file when it needs it, the way the installer does.
pub fn quote(v: &str) -> String {
    if v.is_empty() || v.chars().any(|c| c.is_whitespace() || "\"'\\|#$`".contains(c)) {
        format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        v.to_string()
    }
}

/// Rewrite the file with `set` upserted and `unset` removed, keeping every
/// other line (comments, order, the encryption key) exactly as it was.
/// Values in `set` are raw; they are quoted here when they need it. Written to
/// a sibling and renamed, so a crash mid-write never leaves half a file.
///
/// A missing file is not created: on a dev machine there is no box env, and the
/// caller has already applied the change to its own process.
pub fn edit(path: &Path, set: &[(&str, String)], unset: &[&str]) -> Result<bool> {
    let Ok(file) = std::fs::File::open(path) else {
        return Ok(false);
    };
    // Root (`virtues upgrade`) and the service user (the indexer promoting a
    // model change) both rewrite this file. Without a lock, two read-modify-
    // writes interleave and one loses its change. Held until return; the
    // rename replaces the inode, so a waiter re-reads the new file below.
    let _lock = Flock::exclusive(&file)?;
    let contents = std::fs::read_to_string(path)
        .map_err(|e| EnvFileError(format!("read {}: {e}", path.display())))?;
    let key_of = |l: &str| l.trim_start().split_once('=').map(|(k, _)| k.trim().to_string());
    let mut written: Vec<&str> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for line in contents.lines() {
        match key_of(line) {
            Some(k) if unset.contains(&k.as_str()) => {}
            Some(k) => match set.iter().find(|(sk, _)| *sk == k) {
                Some((sk, v)) => {
                    out.push(format!("{sk}={}", quote(v)));
                    written.push(sk);
                }
                None => out.push(line.to_string()),
            },
            None => out.push(line.to_string()),
        }
    }
    for (k, v) in set {
        if !written.contains(k) {
            out.push(format!("{k}={}", quote(v)));
        }
    }
    let mut body = out.join("\n");
    body.push('\n');

    // The file holds the encryption key: the copy is created 0600 (never
    // readable by anyone else, not even for a moment), takes the original's
    // owner, and has a name of its own so a writer that died leaves nothing in
    // another's way.
    //
    // The owner is set through the open file, not by its name. Root runs
    // this in a folder the service user writes in (`virtues storage
    // set-path`), and a name there can be swapped for a link between the
    // write and the change.
    use std::io::Write;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let meta = file.metadata().map_err(|e| EnvFileError(format!("stat {}: {e}", path.display())))?;
    let tmp = path.with_extension(format!("env.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let written = (|| -> std::io::Result<()> {
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        out.write_all(body.as_bytes())?;
        out.sync_all()?;
        std::os::unix::fs::fchown(&out, Some(meta.uid()), Some(meta.gid()))?;
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(EnvFileError(format!("rewrite {}: {e}", path.display())));
    }
    Ok(true)
}

/// An exclusive lock on an open file (`flock` on Unix), released on drop.
struct Flock<'a>(&'a std::fs::File);

impl<'a> Flock<'a> {
    fn exclusive(file: &'a std::fs::File) -> Result<Self> {
        file.lock().map_err(|e| EnvFileError(format!("lock the box env file: {e}")))?;
        Ok(Self(file))
    }
}

impl Drop for Flock<'_> {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_keeps_other_lines_and_round_trips_quotes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("virtues.env");
        std::fs::write(
            &p,
            "# header\nVIRTUES_ENCRYPTION_KEY=abc=\nVIRTUES_EMBED_URL=http://127.0.0.1:18181\nVIRTUES_EMBED_DIMS=256\n",
        )
        .unwrap();
        edit(
            &p,
            &[
                ("VIRTUES_EMBED_URL", "http://127.0.0.1:18183".into()),
                ("VIRTUES_EMBED_QUERY_PROMPT", "task: search result | query: ".into()),
            ],
            &["VIRTUES_EMBED_DIMS"],
        )
        .unwrap();
        let body = std::fs::read_to_string(&p).unwrap();
        assert!(body.starts_with("# header\nVIRTUES_ENCRYPTION_KEY=abc=\n"), "{body}");
        assert!(!body.contains("DIMS"), "{body}");
        let vars = read(&p).unwrap();
        assert_eq!(vars["VIRTUES_EMBED_URL"], "http://127.0.0.1:18183");
        assert_eq!(vars["VIRTUES_EMBED_QUERY_PROMPT"], "task: search result | query: ");
        assert_eq!(vars["VIRTUES_ENCRYPTION_KEY"], "abc=");
    }

    #[test]
    fn the_env_file_follows_the_manifest_data_dir_unless_overridden() {
        use crate::install_manifest::InstallManifest;
        assert_eq!(resolve_from(None, None, None), PathBuf::from("/var/lib/virtues/virtues.env"));
        let moved = InstallManifest { data_dir: Some(PathBuf::from("/srv/virtues")), ..Default::default() };
        assert_eq!(resolve_from(None, None, Some(&moved)), PathBuf::from("/srv/virtues/virtues.env"));
        let no_dir = InstallManifest::default();
        assert_eq!(resolve_from(None, None, Some(&no_dir)), PathBuf::from("/var/lib/virtues/virtues.env"));
        assert_eq!(
            resolve_from(Some("/tmp/drill.env".into()), Some("/tmp/root".into()), Some(&moved)),
            PathBuf::from("/tmp/drill.env")
        );
        assert_eq!(
            resolve_from(None, Some("/tmp/root".into()), Some(&moved)),
            PathBuf::from("/tmp/root/virtues.env"),
            "the env file moves with the state root override"
        );
        assert_eq!(resolve_from(Some("".into()), None, Some(&moved)), PathBuf::from("/srv/virtues/virtues.env"));
    }

    #[test]
    fn the_installed_env_file_follows_the_manifest_and_nothing_else() {
        use crate::install_manifest::InstallManifest;
        assert_eq!(installed_path_in(None), PathBuf::from("/var/lib/virtues/virtues.env"));
        let mac = InstallManifest {
            data_dir: Some(PathBuf::from("/Library/Application Support/Virtues")),
            ..Default::default()
        };
        assert_eq!(
            installed_path_in(Some(&mac)),
            PathBuf::from("/Library/Application Support/Virtues/virtues.env")
        );
    }

    #[test]
    fn root_takes_only_virtues_settings_from_the_env_file() {
        for key in ["DATABASE_URL", "STORAGE_PATH", "VIRTUES_ENCRYPTION_KEY", "VIRTUES_INFERENCE"] {
            assert!(root_takes(key), "{key}");
        }
        for key in [
            "SSL_CERT_FILE",
            "SSL_CERT_DIR",
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "DYLD_INSERT_LIBRARIES",
            "LD_PRELOAD",
            "PATH",
            "HOME",
            "TMPDIR",
            "PGHOST",
            "VIRTUES_DATA_DIR",
            "VIRTUES_PDFIUM_PATH",
            "INSTALL_PREFIX",
        ] {
            assert!(!root_takes(key), "{key}");
        }
    }

    #[test]
    fn a_missing_file_is_left_missing() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("absent.env");
        assert!(!edit(&p, &[("K", "v".into())], &[]).unwrap());
        assert!(!p.exists());
    }
}
