//! Running the door (`virtues-door`), the process strangers holding a link
//! can reach.
//!
//! **It runs only while something is shared.** A box with no live
//! publication answers no one, so the supervisor starts the door when the
//! first link goes live and stops it when the last one is revoked or expires.
//! [`wake`] nudges it after a change instead of waiting for the next check.
//!
//! On a server the door runs in the sandbox (`crate::sandbox`), as
//! `api::code` runs model code: the bundle directory read-only, and the
//! server's data, the database socket and loopback all out of reach. It
//! reaches the internet, because it homes on the relay, and nothing on the
//! server but its own files. On Linux that is a transient `systemd-run` unit
//! with a throwaway uid (`DynamicUser`), its key handed to it by systemd as a
//! credential. On a Mac it is a Seatbelt profile around the service account,
//! which may read the key file and nothing else of the door's directory.
//!
//! A release build without the sandbox's program does not start the door at
//! all, rather than run it unsandboxed. A debug build without it (a dev
//! machine) runs it as a plain child with an empty environment.
//!
//! The door's key belongs to the core: it is a box secret
//! (`crate::secrets`), so it travels with database backups
//! (`api::publications::door_key`). Before each start the supervisor writes
//! it to a file only the server's user can read, which systemd hands to the
//! door as a credential, and rebuilds the bundle directory from the database
//! (`api::publications::materialize`). A restore therefore brings every live
//! link back as it was.
//!
//! The core listens on a Unix socket for the door's two requests (a live
//! page's approved query, and "a page was opened"), answered by
//! `api::publications::answer`. On a box that socket is bound into the
//! door's sandbox at `/run/virtues-core.sock` and is the only thing inside it
//! that leads anywhere on the box.

use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use sqlx::PgPool;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Notify;

use crate::api::publications;
use crate::sandbox::{Backend, Bind, Running, Unit};

/// The transient unit's name on a box.
const UNIT: &str = "virtues-door";

/// How often the supervisor rechecks whether anything is shared, when
/// nothing wakes it sooner (expiry is the case nothing wakes it for).
const RECHECK: Duration = Duration::from_secs(60);

/// The wait before restarting a door that exited on its own, doubled per
/// consecutive failure up to [`MAX_BACKOFF`].
const MIN_BACKOFF: Duration = Duration::from_secs(5);
const MAX_BACKOFF: Duration = Duration::from_secs(300);

fn notify() -> &'static Notify {
    static N: OnceLock<Notify> = OnceLock::new();
    N.get_or_init(Notify::new)
}

/// Tell the supervisor the set of live publications may have changed.
pub fn wake() {
    notify().notify_one();
}

/// Where the door finds the core inside its sandbox.
const SOCKET_IN_SANDBOX: &str = "/run/virtues-core.sock";

/// Where the door finds its bundles inside its sandbox.
const BUNDLES_IN_SANDBOX: &str = "/pub";

/// Where the door finds its key under Seatbelt, which has no credentials.
const KEY_IN_SANDBOX: &str = "/run/door.key";

const DOOR_LOG: &str = "virtues_door=info,iroh=warn";

/// Start the supervisor and the core's socket. Call once, from the server's
/// startup.
pub fn maybe_spawn(pool: PgPool) {
    let listener_pool = pool.clone();
    tokio::spawn(async move {
        if let Err(e) = listen(listener_pool).await {
            tracing::error!(error = %e, "door: the core's socket failed; live pages and open counts are off");
        }
    });
    tokio::spawn(async move { supervise(pool).await });
}

/// The core's socket. Under the publication state directory when that path
/// fits a Unix socket address; a dev checkout's deep path may not, and then
/// the temporary directory.
pub fn core_socket_path() -> std::path::PathBuf {
    let preferred = publications::door_dir().join("core.sock");
    if preferred.as_os_str().len() < 100 {
        return preferred;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&preferred, &mut h);
    std::env::temp_dir().join(format!("virtues-core-{:x}.sock", std::hash::Hasher::finish(&h)))
}

async fn listen(pool: PgPool) -> anyhow::Result<()> {
    use tokio::io::AsyncWriteExt;
    let path = core_socket_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(&path);
    let listener = tokio::net::UnixListener::bind(&path)?;
    // The door runs as a throwaway uid; the socket is reachable only where it
    // is bound into the door's sandbox, and asks need a live link's token.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666))?;
    }
    loop {
        let (stream, _) = listener.accept().await?;
        let pool = pool.clone();
        tokio::spawn(async move {
            let (read, mut write) = stream.into_split();
            let mut line = String::new();
            let mut reader = BufReader::new(tokio::io::AsyncReadExt::take(read, 64 * 1024));
            if reader.read_line(&mut line).await.is_err() {
                return;
            }
            let answer = match serde_json::from_str::<virtues_door::core::CoreRequest>(line.trim()) {
                Ok(request) => publications::answer(&pool, request).await,
                Err(_) => virtues_door::core::CoreAnswer { ok: false, rows: None },
            };
            if let Ok(mut out) = serde_json::to_vec(&answer) {
                out.push(b'\n');
                let _ = write.write_all(&out).await;
            }
        });
    }
}

async fn anything_shared(pool: &PgPool) -> bool {
    match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM app_publications \
         WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now()))",
    )
    .fetch_one(pool)
    .await
    {
        Ok(b) => b,
        Err(e) => {
            // Not knowing is treated as "nothing shared": the door stays shut
            // until the question can be answered.
            tracing::warn!(error = %e, "door: could not check for live publications");
            false
        }
    }
}

async fn supervise(pool: PgPool) {
    let mut backoff = MIN_BACKOFF;
    loop {
        if !anything_shared(&pool).await {
            let _ = tokio::time::timeout(RECHECK, notify().notified()).await;
            continue;
        }
        let Some(mut door) = start(&pool).await else {
            tokio::time::sleep(MAX_BACKOFF).await;
            continue;
        };
        tracing::info!("door: started");
        let started = std::time::Instant::now();

        // Run until the door exits, or nothing is shared any more.
        let exited = loop {
            tokio::select! {
                status = door.child.wait() => break Some(status),
                _ = tokio::time::timeout(RECHECK, notify().notified()) => {
                    if !anything_shared(&pool).await {
                        break None;
                    }
                }
            }
        };
        match exited {
            None => {
                stop(&mut door).await;
                tracing::info!("door: stopped, nothing is shared");
                backoff = MIN_BACKOFF;
            }
            Some(status) => {
                tracing::warn!(?status, "door: exited; restarting");
                door.kill().await;
                stop_unit().await;
                if started.elapsed() > MAX_BACKOFF {
                    backoff = MIN_BACKOFF;
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
        }
    }
}

/// Where the core writes the door key for systemd (or a dev door) to read.
fn key_file() -> std::path::PathBuf {
    publications::door_dir().join("door.key")
}

/// Write the door key to `path` where only this user can read it. The copy is
/// created 0600, so no other user can open it even for a moment, and is
/// renamed into place. A copy a crash left behind is removed first, because
/// the mode applies only to a file this call creates.
fn write_key_file(path: &Path, seed: &[u8; 32]) -> std::io::Result<()> {
    use std::io::Write;

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("key.tmp");
    match std::fs::remove_file(&tmp) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        let mut file = options.open(&tmp)?;
        file.write_all(seed)?;
        file.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Launch the door, with its key in place and the bundle directory matching
/// the database.
async fn start(pool: &PgPool) -> Option<Running> {
    let Some(relay) = crate::relay::relay_for_door(pool).await else {
        tracing::info!("door: the relay is off, so shared links cannot be served");
        return None;
    };
    let bundles = publications::bundles_dir();
    if let Err(e) = std::fs::create_dir_all(&bundles) {
        tracing::error!(error = %e, dir = %bundles.display(), "door: cannot create the bundle directory");
        return None;
    }
    let seed = match publications::door_key(pool).await {
        Ok(seed) => seed,
        Err(e) => {
            tracing::error!(error = %e, "door: no key, so shared links cannot be served");
            return None;
        }
    };
    if let Err(e) = write_key_file(&key_file(), &seed) {
        tracing::error!(error = %e, "door: could not write its key file");
        return None;
    }
    if let Err(e) = publications::materialize(pool, &bundles).await {
        tracing::error!(error = %e, "door: could not rebuild the shared pages");
        return None;
    }
    let program = crate::applet_runner::resolve_program("virtues-door");
    let backend = Backend::for_this_server();
    let spawned = match door_unit(&bundles, backend).sandbox() {
        Some(sb) => {
            if sb.backend() == Backend::Systemd {
                // A unit left by a previous run of the server would make the
                // new one fail to start under the same name.
                stop_unit().await;
            }
            let argv = sandboxed_argv(&program, relay.as_str(), &|inside| sb.seen(inside), backend);
            let Some(mut cmd) = sb.command(&argv, &[("RUST_LOG", DOOR_LOG)]) else {
                tracing::error!("door: could not build its sandboxed command");
                return None;
            };
            cmd.kill_on_drop(true);
            sb.spawn(cmd)
        }
        None if cfg!(debug_assertions) => {
            let mut cmd = direct(&program, &bundles, relay.as_str());
            cmd.kill_on_drop(true);
            Running::direct(cmd)
        }
        None => {
            tracing::error!(
                program = backend.program(),
                "door: the sandbox is unavailable; refusing to serve links unsandboxed"
            );
            return None;
        }
    };
    match spawned {
        Ok(door) => Some(door),
        Err(e) => {
            tracing::error!(error = %e, program = %program.display(), "door: could not start");
            None
        }
    }
}

async fn stop(door: &mut Running) {
    stop_unit().await;
    door.kill().await;
}

/// Stop the transient unit, if this is a Linux box and one exists.
async fn stop_unit() {
    if crate::applet_runner::which_systemd_run().is_some() {
        let _ = Command::new("sudo")
            .args(["-n", "systemctl", "stop", &format!("{UNIT}.service")])
            .output()
            .await;
    }
}

/// The door's sandbox, separate so a test can hold the boundary in place:
/// the bundles read-only, the core's socket, its key, the internet without
/// loopback, and no time limit.
fn door_unit(bundles: &Path, backend: Backend) -> Unit {
    let mut binds = vec![
        Bind { host: bundles.to_path_buf(), inside: BUNDLES_IN_SANDBOX.into(), writable: false },
        Bind { host: core_socket_path(), inside: SOCKET_IN_SANDBOX.into(), writable: true },
    ];
    let mut extra = vec!["Restart=no".to_string()];
    match backend {
        // The key is the core's (a box secret). systemd reads the file the
        // core writes and hands it to this unit alone, under
        // $CREDENTIALS_DIRECTORY, so the throwaway uid never needs access to
        // the server's files.
        Backend::Systemd => extra.push(format!("LoadCredential=door.key:{}", key_file().display())),
        // Under Seatbelt the door runs as the server's own account, which
        // owns the file; the profile lets it read that file and nothing
        // beside it.
        Backend::Seatbelt => binds.push(Bind { host: key_file(), inside: KEY_IN_SANDBOX.into(), writable: false }),
    }
    Unit {
        timeout_secs: 0,
        memory_max: "256M",
        working_directory: "/",
        binds,
        internet: true,
        name: Some(UNIT),
        cpu_percent: 100,
        extra,
        ..Unit::default()
    }
}

/// The door's command line inside its sandbox. `seen` turns a path inside
/// the sandbox into the one the door sees (`Sandbox::seen`).
fn sandboxed_argv(program: &Path, relay: &str, seen: &dyn Fn(&str) -> String, backend: Backend) -> Vec<String> {
    let mut argv = vec![
        program.display().to_string(),
        "--root".to_string(),
        seen(BUNDLES_IN_SANDBOX),
        "--relay".to_string(),
        relay.to_string(),
        "--core-socket".to_string(),
        seen(SOCKET_IN_SANDBOX),
    ];
    if backend == Backend::Seatbelt {
        argv.extend(["--key-file".to_string(), seen(KEY_IN_SANDBOX)]);
    }
    argv
}

fn direct(program: &Path, bundles: &Path, relay: &str) -> Command {
    let mut cmd = Command::new(program);
    // Nothing of the server's environment: no database URL, no secrets.
    cmd.env_clear()
        .env("RUST_LOG", DOOR_LOG)
        .arg("--root")
        .arg(bundles)
        .arg("--key-file")
        .arg(key_file())
        .args(["--relay", relay])
        .arg("--core-socket")
        .arg(core_socket_path());
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_properties_pin_the_boundary() {
        let props = door_unit(Path::new("/b"), Backend::Systemd).properties();
        for must in [
            "DynamicUser=yes",
            "NoNewPrivileges=yes",
            "ProtectSystem=strict",
            "IPAddressDeny=localhost",
            "InaccessiblePaths=-/var/lib/virtues",
            "InaccessiblePaths=-/run/postgresql",
            "BindReadOnlyPaths=/b:/pub",
        ] {
            assert!(props.iter().any(|p| p == must), "missing {must}");
        }
        assert!(!props.iter().any(|p| p.starts_with("User=")), "a named user replaces the throwaway uid");
        assert!(
            props.iter().any(|p| p.starts_with("LoadCredential=door.key:")),
            "the key arrives as a credential from the core's stored copy"
        );
        assert!(!props.iter().any(|p| p.starts_with("StateDirectory=")), "the door keeps no key of its own");
        let writable: Vec<_> = props.iter().filter(|p| p.starts_with("BindPaths=")).collect();
        assert_eq!(writable.len(), 1, "only the core's socket: {writable:?}");
        assert!(writable[0].ends_with(":/run/virtues-core.sock"));
        assert!(!props.iter().any(|p| p.starts_with("RuntimeMaxSec=")), "the door runs until it is stopped");
        assert!(!props.iter().any(|p| p == "PrivateNetwork=yes"), "the door homes on the relay");
        assert!(!props.iter().any(|p| p.starts_with("TemporaryFileSystem=/run")), "the resolver's files stay");
    }

    /// Under Seatbelt the door reads its key file and nothing else of its
    /// directory, has the internet without loopback, and is told the real
    /// paths of what it was given.
    #[test]
    fn the_seatbelt_door_reads_only_its_key_and_bundles() {
        let unit = door_unit(Path::new("/b"), Backend::Seatbelt);
        assert!(unit.internet && unit.timeout_secs == 0 && !unit.postgres);
        let places = crate::sandbox::seatbelt::Places {
            scratch: "/s/run-1".into(),
            postgres_socket_dir: "/pg/run".into(),
            hidden: vec!["/state".into()],
            never: vec!["/state/virtues.env".into()],
        };
        let profile = crate::sandbox::seatbelt::profile_for(&unit, &places, Some(Path::new("/usr/local/libexec/virtues/virtues-door")));
        let key = key_file();
        assert!(profile.contains(&format!("(allow file-read* process-exec (subpath \"{}\"))", key.display())), "{profile}");
        assert!(profile.contains("(allow file-read* process-exec (subpath \"/b\"))"));
        assert!(profile.contains("(deny network-outbound (remote ip \"localhost:*\"))"));
        assert!(!profile.contains("/pg/run\")))"), "no database");
        assert!(profile.contains("/usr/local/libexec/virtues/virtues-door"), "the door may start");
        let argv = sandboxed_argv(Path::new("/bin/virtues-door"), "https://relay.example", &|p| format!("/host{p}"), Backend::Seatbelt);
        assert_eq!(argv[2], "/host/pub");
        assert_eq!(argv[argv.len() - 2..], ["--key-file".to_string(), "/host/run/door.key".to_string()]);
        let systemd = sandboxed_argv(Path::new("/bin/virtues-door"), "https://relay.example", &|p| p.to_string(), Backend::Systemd);
        assert!(!systemd.iter().any(|a| a == "--key-file"), "systemd hands the key over as a credential");
    }

    /// The key file is 0600 from creation, and a world-readable copy a crash
    /// left behind is replaced rather than reused with its old mode.
    #[cfg(unix)]
    #[test]
    fn the_key_file_is_never_readable_by_others() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("door").join("door.key");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let stale = path.with_extension("key.tmp");
        std::fs::write(&stale, b"stale").unwrap();
        std::fs::set_permissions(&stale, std::fs::Permissions::from_mode(0o644)).unwrap();

        write_key_file(&path, &[7u8; 32]).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), [7u8; 32]);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "mode {mode:o}");
        assert!(!stale.exists());
    }

    #[test]
    fn the_direct_door_inherits_no_environment() {
        let cmd = direct(Path::new("/bin/virtues-door"), Path::new("/b"), "https://relay.example");
        let envs: Vec<_> = cmd.as_std().get_envs().collect();
        assert!(envs.iter().all(|(k, _)| *k == "RUST_LOG"), "{envs:?}");
    }
}
