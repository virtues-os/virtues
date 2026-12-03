//! Running skill code that did not ship with the box, in the sandbox.
//!
//! Code that did not ship, which is code a person put in the state root,
//! runs in a transient unit from [`crate::sandbox`]: a throwaway user, no
//! network of its own (so no route to the box's API on loopback), and the
//! box's data hidden. It costs an author nothing. Into that unit it gets:
//!
//! - its folder, read-only, at `/skill`, which is also its working
//!   directory;
//! - its own lake folder, `lake/skills/<name>/`, writable at `/lake`, with
//!   `STORAGE_PATH` pointing there. The runner indexes the folder into
//!   `lake_objects` after each run, and refuses a run while the folder is
//!   over [`LAKE_FOLDER_LIMIT_BYTES`];
//! - the whole lake read-only at `/data/lake`;
//! - the Postgres socket, with `DATABASE_URL` logged in as the shared skill
//!   writer (`virtues_skill_writer`), which writes skill schemas and
//!   nothing else;
//! - its credentials as a file, `$CREDENTIALS_DIRECTORY/credentials.json`
//!   (systemd `LoadCredential=`), which only the run can read. The stdin
//!   input carries `"credentials": null`;
//! - its environment, including declared keys, from a file only PID 1 reads;
//! - the internet through an egress proxy for the run ([`crate::egress`]),
//!   which reaches any public host, refuses the box and its network, and
//!   records every request on the run, where the owner sees it.
//!
//! Shipped code keeps running directly as the box user, outside all of this.
//! The design is in agents/build/skill-shape.md, under "What a skill may
//! do".

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::process::Command;

use crate::error::{Error, Result};
use crate::sandbox::{Bind, Unit};

/// The skill's folder inside the unit.
const FOLDER: &str = "/skill";
/// The skill's own lake folder inside the unit.
const LAKE: &str = "/lake";
/// The whole lake inside the unit, for a skill granted `lake`.
const WHOLE_LAKE: &str = "/data/lake";
/// The credential's name under `$CREDENTIALS_DIRECTORY`.
const CREDENTIALS: &str = "credentials.json";

/// Memory ceiling for a sandboxed skill. Generous, because a sync can be
/// memory-hungry, but bounded, so a runaway import cannot take the box out.
const MEMORY_MAX: &str = "1G";

/// The most a skill's lake folder may hold before its runs are refused.
const LAKE_FOLDER_LIMIT_BYTES: i64 = 2 * 1024 * 1024 * 1024;

/// The most files one index pass reads, so a folder of millions of tiny
/// files cannot hold the runner.
const MAX_INDEXED_FILES: usize = 10_000;

/// Where a skill's code runs.
#[derive(Debug, PartialEq)]
pub(super) enum Placement {
    /// Spawned directly as the box user: shipped code, or a developer
    /// machine without systemd.
    Direct,
    Sandbox,
}

/// Decide where code runs. Shipped code runs directly. Elsewhere code runs
/// in the sandbox. Only a debug build, which is a developer machine, runs it
/// directly when there is no systemd. A release build without the sandbox
/// refuses, on any platform, matching the `shell` tool: the moment the
/// sandbox quietly stops applying is the moment it stops being one.
pub(super) fn placement(shipped: bool) -> Result<Placement> {
    if shipped {
        return Ok(Placement::Direct);
    }
    if !cfg!(target_os = "linux") || super::which_systemd_run().is_none() {
        if cfg!(debug_assertions) {
            tracing::warn!("systemd-run unavailable; running unsandboxed (debug build only)");
            return Ok(Placement::Direct);
        }
        return Err(Error::Other(
            "skill sandbox (systemd-run) is unavailable; refusing to run imported code unsandboxed".to_string(),
        ));
    }
    Ok(Placement::Sandbox)
}

/// The environment a sandboxed run gets. Not the server's: no `DATABASE_URL`
/// of the server's own, no box API key, no paths into the box's data.
pub(super) fn env(run_id: &str, declared: Vec<(String, String)>) -> Vec<(String, String)> {
    env_with(run_id, declared, crate::database::restricted::socket_url)
}

/// [`env`], with the function that builds a login's URL passed in
/// (`restricted::socket_url`). The run logs in as the skill writer, and gets
/// no `DATABASE_URL` when that function has no URL to give.
fn env_with(
    run_id: &str,
    declared: Vec<(String, String)>,
    login_url: impl FnOnce(crate::database::restricted::Login) -> Option<String>,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = ["LANG", "LC_ALL", "TZ"]
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| ((*k).to_string(), v)))
        .collect();
    match login_url(crate::database::restricted::Login::Writer) {
        Some(url) => out.push(("DATABASE_URL".into(), url)),
        None => tracing::warn!("no secret to derive the skill writer login from; the run gets no DATABASE_URL"),
    }
    out.push(("STORAGE_PATH".into(), LAKE.into()));
    out.push((crate::virtues_api::client::SKILL_RUN_ENV.into(), run_id.into()));
    out.extend(declared);
    out
}

/// The skill's own lake folder on the host, `lake/skills/<name>/`, and the
/// `storage_key` prefix its files are indexed under.
fn lake_folder(skill_id: &str) -> (PathBuf, String) {
    let name = crate::scheduler::skills::skill_slug(skill_id).unwrap_or_else(|| skill_id.to_string());
    let prefix = format!("{}/{name}/", crate::storage::lake::SKILLS_FOLDER);
    (crate::storage::lake::lake_root().join(&prefix), prefix)
}

/// Make the lake folder writable by the run's throwaway user. That user
/// changes every run, so the folder is world-writable inside a lake the
/// unit otherwise cannot see; the sandbox's `UMask=0000` keeps what each run
/// leaves usable by the next.
fn prepare_lake_folder(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir)
        .map_err(|e| Error::Other(format!("could not create the skill's lake folder {}: {e}", dir.display())))?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o777))
        .map_err(|e| Error::Other(format!("could not open the skill's lake folder {}: {e}", dir.display())))
}

/// The egress proxy for one run, with its socket in a folder only the box
/// user can open.
pub(crate) fn start_proxy(run_id: &str) -> Result<crate::egress::Proxy> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let grant = crate::egress::Grant::new();
    let dir = crate::paths::data_dir().join("egress");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .and_then(|_| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)))
        .map_err(|e| Error::Other(format!("could not create the egress folder {}: {e}", dir.display())))?;
    let path = dir.join(format!("{run_id}.sock"));
    let _ = std::fs::remove_file(&path);
    crate::egress::Proxy::start(&path, grant)
        .map_err(|e| Error::Other(format!("could not start the egress proxy at {}: {e}", path.display())))
}

/// Write what a run's proxy saw onto the run.
pub(crate) async fn record_requests(db: &PgPool, run_id: &str, requests: &[crate::egress::Request]) -> Result<()> {
    for r in requests {
        sqlx::query(
            "INSERT INTO app_skill_run_requests (run_id, host, method, sent_bytes, received_bytes, refused_reason)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(run_id)
        .bind(&r.host)
        .bind(&r.method)
        .bind(r.bytes_sent as i64)
        .bind(r.bytes_received as i64)
        .bind(&r.refused)
        .execute(db)
        .await?;
    }
    Ok(())
}

/// The run's command, and the files it needs until it ends.
#[allow(clippy::too_many_arguments)]
pub(super) fn command(
    skill_id: &str,
    program: &Path,
    args: &[String],
    timeout: std::time::Duration,
    env: &[(String, String)],
    credentials: Option<&serde_json::Value>,
    egress: Option<&Path>,
) -> Result<(Command, Vec<super::RunFile>)> {
    let folder = crate::skill_templates::dir_for_skill_id(skill_id)
        .map(|d| crate::skill_templates::resolve_skill_dir(&d))
        .filter(|p| p.is_dir());
    let (lake, _) = lake_folder(skill_id);
    prepare_lake_folder(&lake)?;

    let mut binds = vec![Bind { host: lake, inside: LAKE.into(), writable: true }];
    if let Some(folder) = &folder {
        binds.push(Bind { host: folder.clone(), inside: FOLDER.into(), writable: false });
    }
    binds.push(Bind { host: crate::storage::lake::lake_root(), inside: WHOLE_LAKE.into(), writable: false });

    // Secrets reach PID 1 in files rather than on the command line, where
    // any local user could read them in `ps` and sudo writes them to the
    // journal. PID 1 reads them before it builds the unit's namespace, so
    // denying the unit their folder does not stop it.
    let mut files = vec![super::RunFile::write("env", super::env_file_contents(env).as_bytes())?];
    let mut extra = vec![
        format!("EnvironmentFile={}", files[0].path.display()),
        format!("InaccessiblePaths={}", super::RunFile::dir().display()),
    ];
    if let Some(credentials) = credentials {
        let bytes = serde_json::to_vec(credentials)
            .map_err(|e| Error::Other(format!("failed to serialize credentials: {e}")))?;
        let file = super::RunFile::write("json", &bytes)?;
        extra.push(format!("LoadCredential={CREDENTIALS}:{}", file.path.display()));
        files.push(file);
    }

    let unit = Unit {
        timeout_secs: timeout.as_secs() as u32,
        memory_max: MEMORY_MAX,
        working_directory: if folder.is_some() { FOLDER } else { "/tmp" },
        binds,
        egress: egress.map(Path::to_path_buf),
        postgres: true,
        extra,
        ..Unit::default()
    };
    // systemd-run resolves argv[0] on the host, before the mounts exist, so
    // the program is reached through env inside the unit.
    let inside = |s: &str| inside_path(s, folder.as_deref());
    let mut argv = vec!["/usr/bin/env".to_string(), inside(&program.to_string_lossy())];
    argv.extend(args.iter().map(|a| inside(a)));
    let cmd = unit
        .command(&argv, &[("HOME", "/tmp")])
        .ok_or_else(|| Error::Other("skill sandbox (systemd-run) is unavailable".to_string()))?;
    Ok((cmd, files))
}

/// A path under the skill's folder on the host, as the unit sees it.
fn inside_path(arg: &str, folder: Option<&Path>) -> String {
    if let Some(folder) = folder {
        if let Ok(rest) = Path::new(arg).strip_prefix(folder) {
            return Path::new(FOLDER).join(rest).to_string_lossy().into_owned();
        }
    }
    arg.to_string()
}

/// A sentence refusing the run while the skill's lake folder is over its
/// limit, or `None`.
///
/// Measured on disk, every file and folder, not from the index: the index
/// reads at most [`MAX_INDEXED_FILES`] and is only as current as its last
/// pass.
pub(super) async fn over_lake_limit(skill_id: &str) -> Result<Option<String>> {
    let (dir, prefix) = lake_folder(skill_id);
    let used = tokio::task::spawn_blocking(move || folder_bytes(&dir))
        .await
        .map_err(|e| Error::Other(format!("lake size task failed: {e}")))? as i64;
    Ok((used > LAKE_FOLDER_LIMIT_BYTES).then(|| {
        format!(
            "This skill's lake folder holds {} MB, over its {} MB limit. Delete files from lake/{prefix} to run it again.",
            used / (1024 * 1024),
            LAKE_FOLDER_LIMIT_BYTES / (1024 * 1024)
        )
    }))
}

/// Index the skill's lake folder into `lake_objects`: a row per file,
/// updated when a file changed, removed when it is gone. Without this a file
/// the code wrote is invisible to the lake's dedupe, retention and replay.
///
/// A file whose size and modified time match its row is not read again.
pub(super) async fn index_lake_folder(db: &PgPool, skill_id: &str) -> Result<usize> {
    let (dir, prefix) = lake_folder(skill_id);
    let files = tokio::task::spawn_blocking(move || list_files(&dir))
        .await
        .map_err(|e| Error::Other(format!("lake index task failed: {e}")))?;

    let known: Vec<(String, i64, serde_json::Value)> = sqlx::query_as(
        "SELECT storage_key, size_bytes, metadata FROM lake_objects \
         WHERE kind = 'skill' AND storage_key LIKE $1 || '%' ESCAPE '\\'",
    )
    .bind(like_escaped(&prefix))
    .fetch_all(db)
    .await?;
    let known: std::collections::HashMap<String, (i64, Option<i64>)> = known
        .into_iter()
        .map(|(k, size, meta)| (k, (size, meta.get("mtime").and_then(|m| m.as_i64()))))
        .collect();

    let mut keys = Vec::with_capacity(files.len());
    let mut changed = 0;
    for f in &files {
        let key = format!("{prefix}{}", f.relative);
        keys.push(key.clone());
        if known.get(&key) == Some(&(f.size as i64, Some(f.mtime))) {
            continue;
        }
        let path = f.path.clone();
        let sha256 = match tokio::task::spawn_blocking(move || sha256_of(&path))
            .await
            .map_err(|e| Error::Other(format!("lake index task failed: {e}")))?
        {
            Ok(h) => h,
            // One file the server cannot read (the run left it 0000) must not
            // stop the rest being indexed. Its old row, if any, stays.
            Err(e) => {
                tracing::warn!(skill_id, file = %f.path.display(), error = %e, "could not read a lake file to index it");
                continue;
            }
        };
        sqlx::query(
            "INSERT INTO lake_objects (id, kind, storage_key, provider, stream_name, size_bytes, sha256, metadata)
             VALUES ($1, 'skill', $2, 'skill', $3, $4, $5, $6)
             ON CONFLICT (storage_key) DO UPDATE SET
                 size_bytes = EXCLUDED.size_bytes, sha256 = EXCLUDED.sha256, metadata = EXCLUDED.metadata
             WHERE lake_objects.kind = 'skill'",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&key)
        .bind(skill_id)
        .bind(f.size as i64)
        .bind(&sha256)
        .bind(serde_json::json!({ "mtime": f.mtime }))
        .execute(db)
        .await?;
        changed += 1;
    }
    sqlx::query(
        "DELETE FROM lake_objects WHERE kind = 'skill' AND storage_key LIKE $1 || '%' ESCAPE '\\' \
         AND storage_key <> ALL($2)",
    )
    .bind(like_escaped(&prefix))
    .bind(&keys)
    .execute(db)
    .await?;
    Ok(changed)
}

/// `prefix` as a LIKE pattern that matches only itself: `_` and `%` are
/// wildcards, and skill names are full of underscores, so `skills/daily_2/`
/// would match another skill's `skills/daily22/`.
fn like_escaped(prefix: &str) -> String {
    prefix.replace('\\', "\\\\").replace('_', "\\_").replace('%', "\\%")
}

/// Bytes under `dir`: every file and folder, links not followed.
fn folder_bytes(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.path().symlink_metadata() else { continue };
            total += meta.len();
            if meta.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    total
}

struct LakeFile {
    path: PathBuf,
    /// Relative to the skill's lake folder, with `/` separators.
    relative: String,
    size: u64,
    /// Seconds since the epoch.
    mtime: i64,
}

/// Every regular file under `dir`, not following symlinks, up to
/// [`MAX_INDEXED_FILES`].
fn list_files(dir: &Path) -> Vec<LakeFile> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.path().symlink_metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                if out.len() >= MAX_INDEXED_FILES {
                    tracing::warn!(dir = %dir.display(), "skill lake folder has more files than one index pass reads");
                    return out;
                }
                let Ok(relative) = entry.path().strip_prefix(dir).map(|p| p.to_string_lossy().replace('\\', "/")) else {
                    continue;
                };
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs() as i64);
                out.push(LakeFile { path: entry.path(), relative, size: meta.len(), mtime });
            }
        }
    }
    out
}

fn sha256_of(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_in_the_skill_folder_is_rewritten_to_where_the_unit_sees_it() {
        let folder = Path::new("/var/lib/virtues/skills/user/tides");
        assert_eq!(inside_path("/var/lib/virtues/skills/user/tides/scripts/fetch.py", Some(folder)), "/skill/scripts/fetch.py");
        assert_eq!(inside_path("python3", Some(folder)), "python3");
        assert_eq!(inside_path("/var/lib/virtues/skills/user/tidesx/a.py", Some(folder)), "/var/lib/virtues/skills/user/tidesx/a.py");
        assert_eq!(inside_path("--flag", None), "--flag");
    }

    /// The login URL is built from invented settings, a Linux server's
    /// socket folder among them, so the test reads nothing from the machine
    /// it runs on and a failure prints no login.
    #[test]
    fn the_env_has_no_server_secrets_and_points_storage_at_the_lake_folder() {
        use crate::database::restricted::socket_url_on;
        let server = "postgres://virtues:server-password@localhost/virtues";
        let invented = |login| socket_url_on(server, "box-secret", Path::new("/run/postgresql"), login);
        let env = env_with("run_1", vec![("OPENAI_API_KEY".into(), "sk-test".into())], invented);
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("STORAGE_PATH"), Some("/lake"));
        assert_eq!(get("OPENAI_API_KEY"), Some("sk-test"));
        assert!(get("VIRTUES_ENCRYPTION_KEY").is_none());
        assert!(get("VIRTUES_API_KEY").is_none());
        let url = get("DATABASE_URL").expect("the run has a DATABASE_URL");
        assert!(url.starts_with("postgres://virtues_skill_writer:"), "the run does not log in as the skill writer");
        assert!(url.ends_with("?host=/run/postgresql"), "the run does not reach the database through its socket folder");
        assert!(
            !url.contains("server-password") && !url.contains("box-secret"),
            "the run's URL carries the server's password or the box secret"
        );
        assert_eq!(env.iter().filter(|(n, _)| n == "DATABASE_URL").count(), 1);

        // With no URL to give, the run gets no DATABASE_URL at all, and so
        // never the server's own.
        let env = env_with("run_1", Vec::new(), |_| None);
        assert!(!env.iter().any(|(n, _)| n == "DATABASE_URL"));
    }

    #[sqlx::test]
    async fn the_lake_folder_is_indexed_after_a_run(pool: PgPool) {
        let id = format!("lake-probe-{}", std::process::id());
        let (dir, prefix) = lake_folder(&id);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("photos")).unwrap();
        std::fs::write(dir.join("notes.txt"), "first").unwrap();
        std::fs::write(dir.join("photos/a.bin"), [0u8; 10]).unwrap();

        assert_eq!(index_lake_folder(&pool, &id).await.unwrap(), 2);
        assert_eq!(index_lake_folder(&pool, &id).await.unwrap(), 0, "unchanged files are not read again");

        std::fs::write(dir.join("notes.txt"), "second, longer").unwrap();
        std::fs::remove_file(dir.join("photos/a.bin")).unwrap();
        assert_eq!(index_lake_folder(&pool, &id).await.unwrap(), 1);

        let rows: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT storage_key, stream_name, size_bytes FROM lake_objects WHERE kind = 'skill' ORDER BY storage_key",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(rows, vec![(format!("{prefix}notes.txt"), id.clone(), 14)]);
        assert!(over_lake_limit(&id).await.unwrap().is_none());

        // `_` in the prefix matches only itself: indexing this skill leaves
        // a neighbor whose name differs in that one character alone.
        sqlx::query(
            "INSERT INTO lake_objects (id, kind, storage_key, provider, stream_name, size_bytes, sha256, metadata) \
             VALUES ('obj_n', 'skill', $1, 'skill', 'n', 1, 'x', '{}')",
        )
        .bind(prefix.replacen("lake_probe_", "lakeXprobe_", 1) + "keep.txt")
        .execute(&pool)
        .await
        .unwrap();
        index_lake_folder(&pool, &id).await.unwrap();
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM lake_objects WHERE id = 'obj_n'").fetch_one(&pool).await.unwrap();
        assert_eq!(left, 1, "indexing one skill deleted another's row");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_lake_limit_counts_every_file_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("a/b/c.bin"), [0u8; 3000]).unwrap();
        std::fs::write(dir.path().join("d.bin"), [0u8; 500]).unwrap();
        assert!(folder_bytes(dir.path()) >= 3500);
    }
}
