//! `install.json` — what the installer declared this box to be.
//!
//! The installer is the only writer (`tools/virtues-installer`, `install.rs`
//! `write_install_manifest`); everything here reads. That direction is the
//! whole point.
//!
//! ## Why this module exists
//!
//! A decision made once, at install time (which inference topology, which
//! units and files the installer wrote, which state root), is recorded once
//! and read, rather than reconstructed from side effects in each place that
//! needs it. `cli::uninstall` and `cli::upgrade` read the unit list here.
//!
//! ## Absence is meaningful
//!
//! A server with no manifest is either a dev checkout or an install from
//! before this file existed. Every accessor degrades toward the conservative
//! answer rather than failing. A field a manifest lacks reads as what every
//! Linux box used before the field existed, so an older manifest reads the
//! same as it always did.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Where the installer writes it, under the DEFAULT prefix. Inside the shipped
/// tree, not the state root: it describes the *installation*, and an upgrade
/// replacing that tree is exactly when it should be rewritten.
///
/// Use [`manifest_path`], not this — the prefix is not always `/usr/local`.
pub const DEFAULT_MANIFEST_PATH: &str = "/usr/local/share/virtues/install.json";

/// The manifest path for THIS installation, honouring `INSTALL_PREFIX`.
///
/// The installer has always supported a custom prefix
/// (`tools/virtues-installer/src/config.rs` reads `INSTALL_PREFIX` and writes
/// the manifest to `<prefix>/share/virtues/install.json`), but this side only
/// ever looked under `/usr/local`. So on a prefixed install the file was
/// written somewhere the box never read.
///
/// The consequence was worse than a missing file: no manifest is not an
/// error here, so a prefixed install would quietly fall back to defaults
/// (`data_dir` to the literal, the unit list to a probe) with nothing logged,
/// because every caller has a defined behavior for the absent case.
///
/// Env var rather than a build-time constant: the same binary is installed
/// under different prefixes, and it is the installer that knows which.
///
/// Root takes only the default: its `INSTALL_PREFIX` could come from the env
/// file, which the service user writes, and point root at a manifest that
/// user wrote (`box_env::ROOT_IGNORES` strips it at start as well).
pub fn manifest_path() -> PathBuf {
    if running_as_root() {
        return PathBuf::from(DEFAULT_MANIFEST_PATH);
    }
    match std::env::var_os("INSTALL_PREFIX") {
        Some(p) if !p.is_empty() => PathBuf::from(p).join("share/virtues/install.json"),
        _ => PathBuf::from(DEFAULT_MANIFEST_PATH),
    }
}

#[cfg(unix)]
fn running_as_root() -> bool {
    // SAFETY: geteuid cannot fail.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(not(unix))]
fn running_as_root() -> bool {
    false
}

/// [`load_from`], for a manifest this process acts on: refused unless it and
/// the folder holding it belong to root and nobody else can write them. The
/// installer writes it as root, and a manifest anyone else could have written
/// would tell root what to delete and which account to trust.
pub fn load_trusted(path: &Path) -> Option<InstallManifest> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let owned_by_root = |p: &Path| {
            std::fs::symlink_metadata(p).is_ok_and(|m| m.uid() == 0 && m.mode() & 0o022 == 0 && !m.file_type().is_symlink())
        };
        if !path.exists() {
            return None;
        }
        let folder_ok = path.parent().is_some_and(owned_by_root);
        if !owned_by_root(path) || !folder_ok {
            tracing::warn!(
                path = %path.display(),
                "install manifest is not root's alone (it, or its folder, is another user's or writable by others), so this server reads as having none"
            );
            return None;
        }
    }
    load_from(path)
}

/// The OS user the server runs as on a server whose manifest names none.
/// Every Linux box installed before the manifest recorded it uses this name,
/// for its group as well.
pub const DEFAULT_SERVICE_USER: &str = "virtues";

/// Which operating system the installer set this server up on, written as
/// `std::env::consts::OS` spells it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    /// Every server installed before the manifest recorded a platform.
    #[default]
    Linux,
    Macos,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct InstallManifest {
    /// `bundled` | `manual` — which inference topology. Older installs may
    /// say `dragon`, which nothing reads any more.
    #[serde(default)]
    pub profile: String,
    /// Inference sidecar units, without the `.service` suffix.
    #[serde(default)]
    pub sidecars: Vec<String>,
    /// EVERY unit the installer wrote, in stop order.
    #[serde(default)]
    pub units: Vec<String>,
    /// Files outside `/etc/systemd/system` (or `/Library/LaunchDaemons` on a
    /// Mac) that exist only because we put them there.
    #[serde(default)]
    pub extra_files: Vec<String>,
    /// The state root this install was configured with. Read it through
    /// `paths::data_dir`, which applies the default and the override.
    #[serde(default)]
    pub data_dir: Option<PathBuf>,
    /// Firewall rules the installer opened, and only those (a rule already
    /// open was left alone): `firewalld:port:8000/tcp`,
    /// `firewalld:service:mdns`, `ufw:5353/udp`. Uninstall closes exactly
    /// these.
    #[serde(default)]
    pub firewall: Vec<String>,
    /// Which operating system this install is for. Linux when absent.
    #[serde(default)]
    pub platform: Platform,
    /// The OS user the server runs as, which owns the state root. Read it
    /// through [`InstallManifest::service_user`], which applies the default.
    #[serde(default)]
    pub service_user: Option<String>,
    /// The Postgres the installer set up, when it bundled one. Absent on a
    /// Linux box installed with the distro's Postgres. Read it through
    /// `database::cluster`, which applies the defaults.
    #[serde(default)]
    pub postgres: Option<PostgresManifest>,
    /// Where each state location is (`paths::STATE_LOCATIONS`), keyed by its
    /// env key: what the installer used, or what `virtues storage set-path`
    /// or the first root upgrade recorded. Root reads these here, never from
    /// the env file. Only absolute paths are kept.
    #[serde(default)]
    pub state_paths: std::collections::BTreeMap<String, PathBuf>,
}

/// The `postgres` object in `install.json`, for a Postgres the release ships
/// and runs under its own OS account.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PostgresManifest {
    /// Whether the release's own Postgres serves this install.
    #[serde(default)]
    pub bundled: bool,
    /// Its programs: `<prefix>/share/virtues/postgres/<major>/bin`.
    #[serde(default)]
    pub bin_dir: Option<PathBuf>,
    /// The folder that holds everything of it, outside the state root:
    /// `data_dir` and `socket_dir` are inside.
    #[serde(default)]
    pub root: Option<PathBuf>,
    /// The cluster: `<root>/data`.
    #[serde(default)]
    pub data_dir: Option<PathBuf>,
    /// The only place it listens: `<root>/run`.
    #[serde(default)]
    pub socket_dir: Option<PathBuf>,
    /// The OS account it runs as, which owns `root`, with a group of the same
    /// name.
    #[serde(default)]
    pub os_user: Option<String>,
    /// Its service: a systemd unit name or a LaunchDaemon label.
    #[serde(default)]
    pub unit: Option<String>,
}

impl InstallManifest {
    /// The OS user the server runs as: the manifest's, or
    /// [`DEFAULT_SERVICE_USER`].
    pub fn service_user(&self) -> &str {
        self.service_user.as_deref().unwrap_or(DEFAULT_SERVICE_USER)
    }
}

/// Read and cache the manifest.
///
/// Cached for the life of the process: it changes only when the installer or
/// an upgrade runs, and both of those restart the service.
pub fn get() -> &'static Option<InstallManifest> {
    static CACHE: OnceLock<Option<InstallManifest>> = OnceLock::new();
    CACHE.get_or_init(|| load_trusted(&manifest_path()))
}

/// The read itself, taking a path so it is testable without `/usr/local`.
/// Production reads go through [`load_trusted`].
///
/// A malformed manifest reads as absent rather than propagating an error: the
/// box must still boot and serve, and every caller here already has a defined
/// behavior for "no manifest".
pub fn load_from(path: &Path) -> Option<InstallManifest> {
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice::<InstallManifest>(&bytes) {
        Ok(mut m) => {
            // The name reaches `sudo -u`, `chown` and generated unit files, so
            // a name that is not a plain user name is dropped here, once.
            if m.service_user.as_deref().is_some_and(|u| !is_user_name(u)) {
                tracing::warn!(
                    path = %path.display(),
                    service_user = ?m.service_user,
                    "install manifest names a service user that is not a user name, using `{DEFAULT_SERVICE_USER}`"
                );
                m.service_user = None;
            }
            m.state_paths.retain(|_, p| p.is_absolute());
            // The same for the Postgres account, which reaches `sudo -u`,
            // `runuser` and `userdel`; the paths must be absolute.
            if let Some(pg) = m.postgres.as_mut() {
                if pg.unit.as_deref().is_some_and(|u| !is_user_name(u)) {
                    pg.unit = None;
                }
                if pg.os_user.as_deref().is_some_and(|u| !is_user_name(u)) {
                    tracing::warn!(path = %path.display(), os_user = ?pg.os_user, "install manifest names a Postgres account that is not a user name, using the default");
                    pg.os_user = None;
                }
                for dir in [&mut pg.bin_dir, &mut pg.root, &mut pg.data_dir, &mut pg.socket_dir] {
                    if dir.as_deref().is_some_and(|d| !d.is_absolute()) {
                        *dir = None;
                    }
                }
            }
            Some(m)
        }
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                error = %e,
                "install manifest is unreadable — treating this server as having none"
            );
            None
        }
    }
}

/// A name `useradd` and `dscl` both accept: letters, digits, `_`, `-` and
/// `.`, not starting with `-`. Covers `virtues` and macOS's `_virtues` style.
fn is_user_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Record `entries` in the manifest's `state_paths`, keeping everything
/// else in it, by writing a new file beside it and renaming it into place.
/// Root only: the manifest is root's and must stay that way
/// ([`load_trusted`]).
pub fn record_state_paths(entries: &[(String, PathBuf)]) -> std::io::Result<()> {
    record_state_paths_at(&manifest_path(), entries)
}

fn record_state_paths_at(path: &Path, entries: &[(String, PathBuf)]) -> std::io::Result<()> {
    edit_at(path, |obj| {
        let paths = obj.entry("state_paths").or_insert_with(|| serde_json::json!({}));
        if !paths.is_object() {
            *paths = serde_json::json!({});
        }
        for (key, value) in entries {
            paths[key.as_str()] = serde_json::json!(value);
        }
    })
}

/// Remove `keys` from the manifest's `state_paths`, keeping everything else.
/// Root only, as [`record_state_paths`].
pub fn forget_state_paths(keys: &[&str]) -> std::io::Result<()> {
    edit_at(&manifest_path(), |obj| {
        if let Some(paths) = obj.get_mut("state_paths").and_then(|p| p.as_object_mut()) {
            for key in keys {
                paths.remove(*key);
            }
        }
    })
}

/// Set the manifest's `postgres` object to `value`, or remove it with
/// `None`, which reads as the distro's Postgres (`database::cluster`). Root
/// only, as [`record_state_paths`].
pub fn record_postgres(value: Option<serde_json::Value>) -> std::io::Result<()> {
    edit_at(&manifest_path(), |obj| match value {
        Some(v) => {
            obj.insert("postgres".to_string(), v);
        }
        None => {
            obj.remove("postgres");
        }
    })
}

/// Change the manifest at `path` with `change`, keeping every field it does
/// not touch, by writing a new file beside it and renaming it into place.
fn edit_at(path: &Path, change: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) -> std::io::Result<()> {
    use std::io::Write;
    let raw = std::fs::read(path)?;
    let mut doc: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let obj = doc
        .as_object_mut()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "install.json is not an object"))?;
    change(obj);
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o644);
    }
    let mut file = open.open(&tmp)?;
    file.write_all(&serde_json::to_vec_pretty(&doc).expect("a JSON value serializes"))?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

/// The OS user the server runs as, from the manifest, or
/// [`DEFAULT_SERVICE_USER`] when there is no manifest or it names none.
/// Every command that runs something as the server, gives it a file, or
/// recognizes it at the console asks here.
pub fn service_user() -> &'static str {
    get().as_ref().map_or(DEFAULT_SERVICE_USER, InstallManifest::service_user)
}

/// `user:group` for `chown`, giving a file to the service user and its group,
/// which the installer creates with the same name.
pub fn service_owner() -> String {
    let user = service_user();
    format!("{user}:{user}")
}

/// Which operating system the installer set this server up on. Linux when
/// there is no manifest or it names none.
pub fn platform() -> Platform {
    get().as_ref().map_or(Platform::default(), |m| m.platform)
}

/// Inference sidecar units installed right now, for stop/start around an
/// upgrade and for uninstall.
///
/// The manifest says what the installer set up, but upgrades change it since:
/// the reranker is retired on the recommended setup, and a search model change
/// runs `virtues-embed-next` until it finishes (`cli::model_set`). So the list
/// is the manifest's units plus every sidecar Virtues can install, kept to
/// those whose unit file or plist exists, each once under this machine's name
/// for it (`service_units::name`).
pub fn sidecar_units() -> Vec<String> {
    let known = ["virtues-embed", "virtues-rerank", "virtues-embed-next"];
    let mut units: Vec<String> = Vec::new();
    let listed = get().as_ref().map(|m| m.sidecars.clone()).unwrap_or_default();
    for u in listed.iter().map(String::as_str).chain(known) {
        let name = crate::service_units::name(u);
        if !units.contains(&name) {
            units.push(name);
        }
    }
    units.retain(|u| crate::service_units::is_installed(u));
    units
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `INSTALL_PREFIX` moves the manifest path, and its absence keeps the
    /// default.
    ///
    /// The installer has always honoured a custom prefix; this side only ever
    /// looked under `/usr/local`, so on a prefixed box the manifest was written
    /// where nothing read it, and absence fell back to defaults silently.
    #[test]
    fn manifest_path_follows_the_install_prefix() {
        // Serialized against other env-mutating tests by construction: this is
        // the only test in the module and it restores what it finds.
        let saved = std::env::var_os("INSTALL_PREFIX");

        std::env::remove_var("INSTALL_PREFIX");
        assert_eq!(manifest_path(), std::path::Path::new(DEFAULT_MANIFEST_PATH));

        std::env::set_var("INSTALL_PREFIX", "/opt");
        assert_eq!(
            manifest_path(),
            std::path::Path::new("/opt/share/virtues/install.json"),
            "a prefixed install must be found where the installer wrote it"
        );

        // Empty is treated as unset rather than as the root.
        std::env::set_var("INSTALL_PREFIX", "");
        assert_eq!(manifest_path(), std::path::Path::new(DEFAULT_MANIFEST_PATH));

        match saved {
            Some(v) => std::env::set_var("INSTALL_PREFIX", v),
            None => std::env::remove_var("INSTALL_PREFIX"),
        }
    }

    fn write(dir: &Path, body: &str) -> PathBuf {
        let p = dir.join("install.json");
        std::fs::write(&p, body).unwrap();
        p
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("im-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn reads_a_manifest() {
        let d = tmp("bundled");
        let p = write(
            &d,
            r#"{"profile":"bundled",
                "sidecars":["virtues-embed"],
                "units":["virtues-display","virtues","virtues-embed"],
                "extra_files":["/usr/local/lib/virtues/display.py"]}"#,
        );
        let m = load_from(&p).expect("parses");
        assert_eq!(m.sidecars, vec!["virtues-embed"]);
        assert!(m.units.contains(&"virtues-display".to_string()));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A manifest another user owns tells root nothing: it could have been
    /// written to aim root's uninstall at paths of its choosing.
    #[test]
    fn a_manifest_that_is_not_roots_alone_reads_as_absent() {
        let d = tmp("untrusted");
        let p = write(&d, r#"{"data_dir":"/etc"}"#);
        assert!(load_from(&p).is_some(), "it parses");
        if !running_as_root() {
            assert!(load_trusted(&p).is_none(), "owned by the test's user, not root");
        }
        assert!(load_trusted(Path::new("/nonexistent/install.json")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn recording_a_location_keeps_the_rest_of_the_manifest() {
        let d = tmp("record");
        let p = write(&d, r#"{"profile":"bundled","firewall":["ufw:5353/udp"],"state_paths":{"VIRTUES_MAPS_DIR":"/var/lib/virtues/maps"}}"#);
        record_state_paths_at(&p, &[("STORAGE_PATH".into(), PathBuf::from("/mnt/lake"))]).unwrap();
        let m = load_from(&p).unwrap();
        assert_eq!(m.state_paths.get("STORAGE_PATH"), Some(&PathBuf::from("/mnt/lake")));
        assert_eq!(m.state_paths.get("VIRTUES_MAPS_DIR"), Some(&PathBuf::from("/var/lib/virtues/maps")));
        assert_eq!(m.firewall, ["ufw:5353/udp"]);
        assert!(!p.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_relative_state_path_is_dropped() {
        let d = tmp("relative-state");
        let p = write(&d, r#"{"state_paths":{"STORAGE_PATH":"lake","VIRTUES_MAPS_DIR":"/srv/maps"}}"#);
        let m = load_from(&p).unwrap();
        assert_eq!(m.state_paths.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_manifest_reads_as_absent() {
        assert!(load_from(Path::new("/nonexistent/install.json")).is_none());
    }

    #[test]
    fn an_old_manifest_with_an_appliance_key_still_parses() {
        // Servers installed when the installer still wrote `appliance` keep
        // that key forever (`virtues upgrade` does not rewrite the manifest),
        // so an unknown key must not make the manifest unreadable.
        let d = tmp("legacy");
        let p = write(&d, r#"{"profile":"bundled","appliance":true,"sidecars":["virtues-embed"]}"#);
        let m = load_from(&p).expect("parses");
        assert_eq!(m.sidecars.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_manifest_without_platform_or_user_reads_as_a_linux_box() {
        let d = tmp("linux-defaults");
        let p = write(&d, r#"{"profile":"bundled","data_dir":"/var/lib/virtues"}"#);
        let m = load_from(&p).expect("parses");
        assert_eq!(m.platform, Platform::Linux);
        assert_eq!(m.service_user(), DEFAULT_SERVICE_USER);
        assert_eq!(InstallManifest::default().service_user(), "virtues");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_mac_manifest_names_its_platform_and_user() {
        let d = tmp("macos");
        let p = write(
            &d,
            r#"{"profile":"bundled","platform":"macos","service_user":"_virtues",
                "data_dir":"/usr/local/var/virtues"}"#,
        );
        let m = load_from(&p).expect("parses");
        assert_eq!(m.platform, Platform::Macos);
        assert_eq!(m.service_user(), "_virtues");
        assert_eq!(m.data_dir.as_deref(), Some(Path::new("/usr/local/var/virtues")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_service_user_that_is_not_a_user_name_is_dropped() {
        let d = tmp("bad-user");
        for bad in ["", "-virtues", "virtues\nUser=root", "vir tues", "virtues:wheel"] {
            let body = serde_json::json!({ "service_user": bad }).to_string();
            let p = write(&d, &body);
            let m = load_from(&p).expect("the rest of the manifest still reads");
            assert_eq!(m.service_user(), DEFAULT_SERVICE_USER, "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_malformed_manifest_reads_as_absent() {
        let d = tmp("malformed");
        let p = write(&d, "{not json");
        assert!(load_from(&p).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
