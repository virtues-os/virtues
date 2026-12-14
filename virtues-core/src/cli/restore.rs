//! `virtues restore` — destructively restore the box state from a backup
//! tarball produced by `virtues backup`.
//!
//! These checks gate the actual restore:
//!
//!   1. The `virtues` systemd service must be inactive (unless `--force`).
//!   2. The manifest's schema migration version must NOT be newer than the
//!      current binary's. We never restore-into-older-schema — that's an
//!      unfixable data loss surface. The user should `virtues update` to
//!      the matching binary first. (Not `--force`-able.)
//!   3. Every artifact's sha256 must match the manifest. (Not `--force`-able.)
//!   4. The database answers, and this box's disk has room to unpack the
//!      archives and to load the database.
//!
//! Archives are decrypted into a private folder on this box's own disk
//! (`backup::Stage`), never beside the archive. After the database loads,
//! restore runs the system repairs, which set the restricted Postgres logins
//! from the key now in the env file, and then checks that the key opens the
//! restored secrets.

use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::read::GzDecoder;

use super::backup::{Artifact, Manifest, Stage};

/// Directories that only ever exist inside a lake. Presence of any one of them
/// is what distinguishes "this is the lake, replace it" from "the resolver
/// pointed somewhere else entirely".
const LAKE_MARKERS: &[&str] = &["streams", "media", ".media", ".uploads"];

/// Refuse to delete a directory that does not look like a lake.
///
/// Restore replaces the lake wholesale, and the path now comes from
/// configuration rather than a constant. Configuration is precisely the thing
/// that can be wrong: on a box where `STORAGE_PATH` was set to a home directory
/// or a mount root, an unguarded `remove_dir_all` would destroy it — during the
/// one command an operator runs *to recover data*.
///
/// Empty or absent is fine; we are about to create it. Non-empty with no marker
/// is refused. A lake that has only ever held Drive files and no ingested
/// streams would be refused too — the cost of that false positive is a message
/// telling the operator to check `STORAGE_PATH`, which is survivable in a way
/// that deleting the wrong tree is not.
fn assert_replaceable_lake(lake: &Path) -> Result<(), crate::Error> {
    let Ok(entries) = fs::read_dir(lake) else {
        return Ok(()); // absent — restore creates it
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    if names.is_empty() || names.iter().any(|n| LAKE_MARKERS.contains(&n.as_str())) {
        return Ok(());
    }
    Err(crate::Error::Other(format!(
        "refusing to replace {}: it is not empty and contains none of {:?}, so it \
         does not look like a data lake. Check STORAGE_PATH — restore replaces \
         this directory wholesale.",
        lake.display(),
        LAKE_MARKERS
    )))
}

/// Where a restore writes. The mirror of `backup::Sources`, and testable for the
/// same reason: the drill has to be able to aim a real restore at scratch paths
/// and a scratch database instead of at the box it is running on.
pub(crate) struct Targets {
    pub database_url: String,
    pub lake: PathBuf,
    pub skills: PathBuf,
    pub env_file: PathBuf,
}

impl Targets {
    pub(crate) fn from_env() -> Result<Self, crate::Error> {
        Ok(Self {
            database_url: crate::database::normalize_database_url()
                .map_err(|e| crate::Error::Other(format!("DATABASE_URL: {e}")))?,
            lake: crate::storage::lake::lake_root(),
            skills: crate::skill_templates::state_root(),
            // The file the server unit loads. A key restored anywhere else
            // leaves a box that boots fine (`EnvironmentFile=-` makes a
            // missing file non-fatal) and cannot decrypt anything.
            env_file: crate::box_env::path(),
        })
    }
}

pub async fn run(
    path: Option<PathBuf>,
    force: bool,
    from_volume: Option<PathBuf>,
    key_file: Option<PathBuf>,
) -> Result<(), crate::Error> {
    let identity = key_file.as_deref().map(read_keys).transpose()?;

    if let Some(volume_path) = from_volume {
        if !force {
            check_service_inactive()?;
        }
        return run_from_volume(&volume_path, identity.as_ref()).await;
    }

    let Some(path) = path else {
        return Err(crate::Error::Other(
            "give an archive path, or --from-volume <id> to restore from a              registered drive (`virtues volumes ls`)"
                .to_string(),
        ));
    };
    if !path.exists() {
        return Err(crate::Error::Other(format!(
            "{} not found",
            path.display()
        )));
    }

    if !force {
        check_service_inactive()?;
    }

    // Extract into a stage on this box's disk that we can inspect.
    sweep_stages_near(&path);
    ensure_room_to_unpack(std::slice::from_ref(&path))?;
    let stage = open_stage("restore")?;
    let staging = stage.within();
    let staging = staging.as_path();
    println!("→ extracting {}…", path.display());
    extract_into(open_archive(&path, identity.as_ref())?, staging)?;

    let manifest = read_manifest(staging)?;
    println!(
        "→ manifest: binary {}, schema {}, created {}",
        manifest.binary_version, manifest.schema_version, manifest.created_at
    );

    check_schema_compatible(&manifest)?;
    verify_sha256(staging, &manifest.artifacts)?;
    let targets = Targets::from_env()?;
    preflight_database(&targets.database_url)?;
    ensure_room_for_database(&targets, &manifest)?;

    // We've validated everything. Past `begin_changes` is destructive.
    println!();
    println!("⚠  About to overwrite live box state. Press Ctrl-C in 5s to abort.");
    std::thread::sleep(std::time::Duration::from_secs(5));

    super::backup::begin_changes()?;
    apply(staging, &targets)?;

    // Everything above was written by root (restore requires it — it stops the
    // unit, writes the env file, and drives pg_restore). Root extracted the
    // files that `move_tree` moved or copied into place, so the restored trees
    // land root-owned while the service runs as `virtues`. Left
    // that way, the box comes back up unable to write its own state: skill
    // authoring fails with `mkdir failed: Permission denied` and lake writes
    // fail the same way. Hand ownership back before declaring success.
    //
    // Runs last, and never fatally: aborting here would leave a fully restored
    // box refusing to finish over a fixable permission, so a failure prints the
    // exact command instead.
    for dir in [targets.lake.as_path(), targets.skills.as_path()] {
        if dir.is_dir() {
            give_to_service_user(dir);
        }
    }
    super::backup::end_changes();
    // The plaintext goes before the repairs, which hand everything under the
    // data dir to the service user, and before the key check, which may fail
    // the command.
    drop(stage);

    repair_after_restore();
    check_restored_key(&targets)?;
    print_next_steps();
    Ok(())
}

/// Run the system repairs, so the box matches the env file restore just
/// wrote.
///
/// The restricted Postgres logins that chat and skill SQL use have passwords
/// derived from `VIRTUES_ENCRYPTION_KEY` (`database::restricted`). Postgres
/// keeps roles for the whole cluster, so loading a dump never changes them.
/// Restoring onto a reinstalled or new box brings back the archive's key while
/// the logins still match the key the installer made, and the server cannot
/// reset them itself. Every model and skill query would then fail until the
/// next update or `sudo virtues migrate`. The `db-logins` repair reads the
/// key from `<data dir>/virtues.env` on disk, the file `apply` wrote, so it
/// follows the restored key.
///
/// Called before the key check, so the logins match whatever key the env file
/// holds even when that check fails. Root only, and a no-op off Linux: the
/// repairs check both themselves.
fn repair_after_restore() {
    if let Err(why) = super::system_repairs::run() {
        super::ui::warn(&why);
    }
}

/// A stage for decrypting an archive, on this box's own disk.
///
/// The stage is root's and 0700 for the whole restore, and restore works in
/// it only through [`Stage::within`]. `pg_restore` gets the dump on stdin, so
/// the service user never needs a path into it.
///
/// The staging folder that holds the stage goes to the service user, whose
/// backups stage there too: a restore can be the first to make it. `-h`
/// changes a link itself, never what it points to. That user can put a link
/// at the folder's name, and a plain chown would hand over whatever it names.
fn open_stage(purpose: &str) -> Result<Stage, crate::Error> {
    let stage = Stage::create(purpose)?;
    if let Some(root) = stage.path().parent() {
        // Best-effort and quiet: off a box there is no service user, and
        // nothing needs one.
        let _ = Command::new("chown")
            .arg("-h")
            .arg(crate::install_manifest::service_owner())
            .arg(root)
            .output();
    }
    Ok(stage)
}

/// Clear stages earlier runs left: this box's own stale ones, and any an
/// earlier release made beside the archive.
fn sweep_stages_near(archive: &Path) {
    super::backup::sweep_stale_stages();
    if let Some(dir) = archive.parent() {
        super::backup::sweep_legacy_stages(dir);
    }
}

/// Refuse before unpacking when this box's disk cannot hold the archives and
/// still leave the floor free.
///
/// The stage is on the box, never on the backup drive, so a restore needs
/// room here for what it unpacks, while Postgres is still writing to the same
/// disk. The archives' compressed size is a lower bound on what they unpack
/// to. A box short of it would fail partway through unpacking.
///
/// The current lake does not count as free. Restore unpacks and checks every
/// archive before it removes anything, so the old lake is still on the disk
/// when the unpack peaks. Restoring over a box that holds about as much as the
/// archive therefore needs room for both, and the message says so.
fn ensure_room_to_unpack(archives: &[PathBuf]) -> Result<(), crate::Error> {
    let root = super::backup::staging_root();
    let Some(free) = super::backup::free_bytes_under(&root) else {
        return Ok(()); // cannot measure; the unpack itself reports a full disk
    };
    let need: u64 = archives
        .iter()
        .filter_map(|a| fs::metadata(a).ok())
        .map(|m| m.len())
        .sum();
    let floor = super::backup::STAGE_FLOOR_BYTES;
    if free < need.saturating_add(floor) {
        return Err(crate::Error::Other(format!(
            "not enough room on this server to unpack the backup. {} MB is free \
             where restore unpacks it ({}). The archives alone are {} MB, and \
             restore leaves {} MB free so the database can keep working. This \
             server's current data stays on the disk until the backup is unpacked \
             and checked, so the disk needs room for both at once. Restore unpacks \
             on this server, never on the backup drive. Free some space, then run \
             it again. Nothing has been changed.",
            free / (1024 * 1024),
            root.display(),
            need / (1024 * 1024),
            floor / (1024 * 1024),
        )));
    }
    Ok(())
}

/// Refuse before anything is replaced when the restored database will not
/// fit beside the unpacked archive.
///
/// `pg_restore` loads the database while the stage is still on disk, and a
/// load that runs out of room stops halfway, after the lake, skills and env
/// file have been replaced. `--clean` drops the current database first, so
/// the load has the free space plus what that database takes. The dump's own
/// size stands in for the restored database, which is larger once indexes are
/// rebuilt, so this catches only a clear shortfall. It measures the disk that
/// holds the stage, which on a box usually holds Postgres too.
fn ensure_room_for_database(targets: &Targets, manifest: &Manifest) -> Result<(), crate::Error> {
    // `apply` refuses an archive with no dump, and says why.
    let Some(dump) = manifest.artifacts.iter().find(|a| a.path == "db/virtues.dump") else {
        return Ok(());
    };
    let root = super::backup::staging_root();
    let Some(free) = super::backup::free_bytes_under(&root) else {
        return Ok(()); // cannot measure; pg_restore itself reports a full disk
    };
    let current: u64 = psql_lines(
        &targets.database_url,
        "SELECT pg_database_size(current_database())",
    )?
    .first()
    .and_then(|n| n.trim().parse().ok())
    .ok_or_else(|| crate::Error::Other("could not read the size of the current database".into()))?;
    let floor = super::backup::STAGE_FLOOR_BYTES;
    if free.saturating_add(current) < dump.size_bytes.saturating_add(floor) {
        return Err(crate::Error::Other(format!(
            "not enough room on this server to load the restored database. The \
             database dump is {} MB. With the backup unpacked, {} MB is free at {}, \
             and replacing the current database frees {} MB more. Restore leaves {} MB \
             free so the database can keep working. Free some space, then run it \
             again. Nothing has been changed.",
            dump.size_bytes / (1024 * 1024),
            free / (1024 * 1024),
            root.display(),
            current / (1024 * 1024),
            floor / (1024 * 1024),
        )));
    }
    Ok(())
}

/// How many sealed rows restore tries with the restored key. Every row on a
/// typical box; a random sample on one with more.
const KEY_CHECK_ROWS: usize = 2000;

/// Check that the key now in the env file opens the restored `credentials`.
///
/// The database and the key arrive separately: the key from the archive's
/// env file, or this box's own when the archive had none. A key that does not
/// match leaves a box that starts and cannot read a single saved password,
/// sign-in or key, and every secret saved after that is sealed with the wrong
/// key. So restore does not report success until the key opens the table.
///
/// Rows that do not open beside rows that do were sealed with another key, or
/// damaged, before the backup was made: the key is right, so they are a
/// warning, not a failure.
pub(crate) fn check_restored_key(targets: &Targets) -> Result<(), crate::Error> {
    println!("→ checking that the restored key opens the restored secrets…");
    let total: usize = psql_lines(
        &targets.database_url,
        "SELECT count(*) FROM credentials WHERE secrets_ciphertext <> ''",
    )?
    .first()
    .and_then(|n| n.trim().parse().ok())
    .ok_or_else(|| crate::Error::Other("could not count the restored secrets".into()))?;
    if total == 0 {
        println!("→ the backup holds no saved secrets, so there is no key to check");
        return Ok(());
    }
    let sealed = psql_lines(
        &targets.database_url,
        &format!(
            "SELECT secrets_ciphertext FROM credentials WHERE secrets_ciphertext <> '' \
             ORDER BY random() LIMIT {KEY_CHECK_ROWS}"
        ),
    )?;
    let env = targets.env_file.display();
    let (key, source) = key_after_restore(
        &targets.env_file,
        std::env::var(crate::box_env::ENCRYPTION_KEY).ok(),
    );
    let enc = match key {
        Some(key) => Some(
            virtues_helpers::crypto::TokenEncryptor::from_base64_key(&key).map_err(|e| {
                crate::Error::Other(format!(
                    "the {} in {source} is not a valid key ({e}), so none of the {total} \
                     restored secrets can be opened. Put the virtues.env from the server \
                     this backup came from at {env}, run `sudo virtues migrate`, then \
                     start the service.",
                    crate::box_env::ENCRYPTION_KEY
                ))
            })?,
        ),
        None => None,
    };
    let check = crate::secrets::try_key(enc.as_ref(), sealed.iter().map(String::as_str));
    let tried = if check.tried < total {
        format!("{} of the {total} saved secrets, chosen at random", check.tried)
    } else if total == 1 {
        "the one saved secret".to_string()
    } else {
        format!("all {total} saved secrets")
    };

    if check.opens_nothing() {
        let why = if enc.is_none() {
            format!("{source} has no {}", crate::box_env::ENCRYPTION_KEY)
        } else {
            format!("the key in {source} is not the one they were saved with")
        };
        return Err(crate::Error::Other(format!(
            "the files and the database are restored, but {why}. Restore tried \
             {tried}, and none opened. Every saved password, sign-in and key \
             is unreadable until that is fixed.\n\n    \
             Put the virtues.env from the server this backup came from at {env}, \
             run `sudo virtues migrate` so the database logins match its key, then \
             start the service. Until then, do not enter passwords or keys again: \
             anything saved now is sealed with the wrong key."
        )));
    }
    if check.failed() > 0 {
        eprintln!(
            "warning: restore tried {tried}, and {} did not open with the \
             restored key. The rest do, so the key is right: those rows were sealed \
             with another key, or damaged, before the backup was made. Enter them \
             again once the server is running.",
            check.failed(),
        );
    } else {
        println!("→ the restored key opens {tried}");
    }
    Ok(())
}

/// The key the server will read after the restore, and where it is, for
/// messages.
///
/// The env file when it exists: on a box the unit loads it, and this
/// process's own environment still holds the key from before the restore.
/// With no env file, as on a dev machine that keeps its key in a repo `.env`,
/// the server takes its key from its environment, which this process loaded
/// the same way at start (`process_key`).
fn key_after_restore(env_file: &Path, process_key: Option<String>) -> (Option<String>, String) {
    if env_file.exists() {
        return (
            crate::box_env::encryption_key(env_file),
            env_file.display().to_string(),
        );
    }
    (
        process_key.filter(|k| !k.trim().is_empty()),
        format!("this process's environment (there is no {})", env_file.display()),
    )
}

/// One line per row of a single-column query, run through `psql` as the
/// user that can reach the database (`db_command`).
fn psql_lines(database_url: &str, sql: &str) -> Result<Vec<String>, crate::Error> {
    let out = db_command("psql")
        .args(["-X", "-tA", database_url, "-c", sql])
        .output()
        .map_err(|e| crate::Error::Other(format!("could not run psql ({e})")))?;
    if !out.status.success() {
        return Err(crate::Error::Other(format!(
            "the restored database could not be read to check the key: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

/// Build a command that talks to Postgres as whoever can actually authenticate.
///
/// On a box the cluster uses peer auth and restore runs as root, so the call has
/// to drop to the service user (`install_manifest::service_user`) or be
/// refused. Anywhere else — a dev machine, CI, a test — there is no service
/// user and the URL carries explicit credentials, so dropping would break what
/// already works. Decide from the environment rather than assuming either one.
fn db_command(program: &str) -> Command {
    // Reuses update's EUID probe rather than a second copy. A dev Mac run
    // through sudo is root but has no service user, so it does not drop.
    let am_root = super::update::running_as_root();
    let service_user = crate::install_manifest::service_user();
    let service_user_exists = Command::new("id")
        .args(["-u", service_user])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    let program = crate::database::cluster::get().tool(program);
    if am_root && service_user_exists {
        let mut c = Command::new("sudo");
        c.args(["-u", service_user]).arg(program);
        c
    } else {
        Command::new(program)
    }
}

/// Prove the database is reachable before destroying anything.
///
/// `apply` replaces the lake, the skill state and the env file, and only THEN
/// loads the database. A connection failure at that last step therefore leaves
/// a box with restored files and an untouched database — a half-restored state
/// that looks like a completed restore until someone looks closely. It happened
/// on real hardware.
///
/// So prove the connection first, using the same user and URL the restore will
/// actually use. This is the same preflight-then-mutate shape `update` uses,
/// and for the same reason: a clean refusal beats a partial write.
pub(crate) fn preflight_database(database_url: &str) -> Result<(), crate::Error> {
    let out = db_command("psql")
        .args([database_url, "-tAc", "SELECT 1"])
        .output()
        .map_err(|e| {
            crate::Error::Other(format!(
                "could not run psql to check the database ({e}); refusing to \
                 restore, box untouched"
            ))
        })?;
    if !out.status.success() {
        return Err(crate::Error::Other(format!(
            "cannot reach the database as the `virtues` user, so the restore \
             would replace your files and then fail to load the database. \
             Refusing; box untouched.\n\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// The destructive half: everything that writes box state, and nothing else.
///
/// Split out from `run` so the round-trip drill can exercise the real code
/// rather than a reimplementation of it. `run` keeps the parts a test must not
/// perform — the service check, the abort window, and the ownership handback.
pub(crate) fn apply(staging: &Path, targets: &Targets) -> Result<(), crate::Error> {
    println!("→ restoring data lake at {}…", targets.lake.display());
    let staged_lake = staging.join("lake");
    if is_staged_dir(&staged_lake) {
        assert_replaceable_lake(&targets.lake)?;
        let lake = Target::recreate(&targets.lake, "lake")?;
        move_tree(&staged_lake, &lake.within())?;
    }

    // Authored skills. Replace wholesale like the lake: the tarball is the
    // intended state, and a merge would resurrect skills the user deleted.
    // An archive from before the rename to skills keeps them under `applets`.
    let staged_skills = ["skills", "applets"].iter().map(|n| staging.join(n)).find(|p| is_staged_dir(p)).unwrap_or_else(|| staging.join("skills"));
    if is_staged_dir(&staged_skills) {
        println!(
            "→ restoring authored skills at {}…",
            targets.skills.display()
        );
        let skills = Target::recreate(&targets.skills, "skills")?;
        move_tree(&staged_skills, &skills.within())?;
    }

    let staged_env = read_staged_env(&staging.join("env/virtues.env"))?;
    // An archive env file without the key never replaces one with it: that
    // would destroy the only key this box has, for nothing.
    let keeps_own_key = staged_env
        .as_deref()
        .is_some_and(|text| crate::box_env::encryption_key_in(text).is_none())
        && crate::box_env::encryption_key(&targets.env_file).is_some();
    if keeps_own_key {
        eprintln!(
            "warning: the backup's env file has no {}, so this box keeps its own \
             env file at {}. The key check after the database loads says whether \
             that key opens the restored secrets.",
            crate::box_env::ENCRYPTION_KEY,
            targets.env_file.display()
        );
    } else if let Some(text) = staged_env {
        println!("→ restoring env at {}…", targets.env_file.display());
        write_env_file(&targets.env_file, text.as_bytes())?;
    } else {
        // The tarball carries no key, so whether the restored secrets open
        // depends on this box's own key, which `check_restored_key` tests.
        eprintln!(
            "warning: the backup has no env file, so {} stays as it is. The key \
             check after the database loads says whether its key opens the \
             restored secrets.",
            targets.env_file.display()
        );
    }

    println!("→ restoring Postgres database…");
    let dump = staging.join("db/virtues.dump");
    if fs::symlink_metadata(&dump).is_err() {
        return Err(crate::Error::Other(
            "manifest declared no db dump — refusing to leave you with empty data".to_string(),
        ));
    }
    pg_restore(&dump, &targets.database_url)?;
    Ok(())
}

/// A folder restore empties and fills, the lake or the skill folder, reached
/// through the folder it opened rather than through its name.
///
/// The folder above it belongs to the service user, so code running as that
/// user can swap the new folder for a link between restore making it and
/// filling it. Root moving files in by name would then put them wherever the
/// link points, and they would stay root's, since the hand-back's `chown -R`
/// does not follow a link. So restore makes the folder itself, root's and
/// 0700, opens it, checks it (`backup::open_new_folder`), and moves files in
/// through the descriptor (`backup::reach`). When restore is done with it,
/// the folder gets the 0755 a plain `mkdir` would have given it.
struct Target {
    path: PathBuf,
    dir: File,
}

impl Target {
    /// Remove whatever is at `path` and make an empty folder there.
    fn recreate(path: &Path, what: &str) -> Result<Self, crate::Error> {
        use std::os::unix::fs::DirBuilderExt;
        // Removes a link at `path` itself, never what it points to.
        let _ = fs::remove_dir_all(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| crate::Error::Other(format!("create {}: {e}", parent.display())))?;
        }
        fs::DirBuilder::new()
            .mode(0o700)
            .create(path)
            .map_err(|e| crate::Error::Other(format!("create {what} dir {}: {e}", path.display())))?;
        let dir = super::backup::open_new_folder(path)?;
        Ok(Self { path: path.to_path_buf(), dir })
    }

    fn within(&self) -> PathBuf {
        super::backup::reach(&self.path, &self.dir)
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = self.dir.set_permissions(fs::Permissions::from_mode(0o755));
    }
}

/// Open a file in a restore's stage for reading. A link is refused, never
/// followed, and so is anything that is not a regular file.
///
/// Restore runs as root, and root following a link here would read a file the
/// service user cannot, into the lake or the env file that user is then
/// given. Restore makes no links when it unpacks (`extract_into`), so a link
/// here means something changed the stage.
fn open_staged(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(file)
}

/// Whether `path` in a stage is a folder itself, not a link to one.
fn is_staged_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// The archive's env file, or `None` when the archive has none.
fn read_staged_env(path: &Path) -> Result<Option<String>, crate::Error> {
    let mut file = match open_staged(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(crate::Error::Other(format!(
                "read the backup's env file at {}: {e}",
                path.display()
            )))
        }
    };
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|e| crate::Error::Other(format!("read the backup's env file: {e}")))?;
    Ok(Some(text))
}

/// Put the archive's env file at `target`, in place of the file there.
///
/// Written to a new file beside it and renamed over it, so a link at `target`
/// is replaced, never followed. The folder belongs to the service user, which
/// can put a link there, and root writing through it would overwrite the file
/// it names. The new file is 0600, since the key is inside, and keeps the
/// owner of the file it replaces.
///
/// The folder is opened once and both files are reached through it
/// (`backup::reach`), so the new file is made and renamed in that one folder
/// even if something swaps the folder's name in between.
fn write_env_file(target: &Path, contents: &[u8]) -> Result<(), crate::Error> {
    use std::io::Write;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let err = |e: std::io::Error| crate::Error::Other(format!("write env: {e}"));
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(crate::Error::Other(format!("{} is not a file path", target.display())));
    };
    let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
    fs::create_dir_all(parent).map_err(|e| crate::Error::Other(format!("env parent: {e}")))?;
    let folder = File::open(parent).map_err(|e| crate::Error::Other(format!("env parent: {e}")))?;
    let here = super::backup::reach(parent, &folder);
    let target = here.join(name);
    let target = target.as_path();
    let tmp = here.join(format!(".{}.restore-{}", name.to_string_lossy(), std::process::id()));
    // A restore with this pid that stopped here left it.
    let _ = fs::remove_file(&tmp);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(err)?;
    let written = (|| {
        file.write_all(contents)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        let new = file.metadata()?;
        if let Ok(old) = fs::symlink_metadata(target) {
            if old.is_file() && (old.uid(), old.gid()) != (new.uid(), new.gid()) {
                std::os::unix::fs::fchown(&file, Some(old.uid()), Some(old.gid()))?;
            }
        }
        file.sync_all()?;
        fs::rename(&tmp, target)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written.map_err(err)
}

fn print_next_steps() {
    println!();
    println!("✓ restore complete.");
    println!("  Next steps:");
    println!("    {}", crate::service::start_command("virtues"));
    println!("    sudo -u {} virtues pair", crate::install_manifest::service_user());
}

fn check_service_inactive() -> Result<(), crate::Error> {
    crate::service::require_server_stopped()
}

fn read_manifest(staging: &Path) -> Result<Manifest, crate::Error> {
    let mut raw = Vec::new();
    open_staged(&staging.join("manifest.json"))
        .and_then(|mut f| f.read_to_end(&mut raw))
        .map_err(|e| crate::Error::Other(format!("read manifest: {e}")))?;
    parse_manifest(&raw)
}

fn parse_manifest(raw: &[u8]) -> Result<Manifest, crate::Error> {
    serde_json::from_slice::<Manifest>(raw)
        .map_err(|e| crate::Error::Other(format!("parse manifest: {e}")))
}

fn check_schema_compatible(manifest: &Manifest) -> Result<(), crate::Error> {
    // The manifest's `schema_version` is the largest sqlx migration ID
    // applied to the backup's DB. Compare against the migrations we ship.
    // If the backup's schema is newer, refuse — restoring would leave the
    // user on a binary that can't read its own DB.
    let backup_v: u64 = manifest
        .schema_version
        .parse()
        .map_err(|_| crate::Error::Other("manifest schema_version not numeric".to_string()))?;
    let current_v = current_migration_max().unwrap_or(0);
    if backup_v > current_v {
        return Err(crate::Error::Other(format!(
            "backup schema (v{backup_v}) is newer than this binary's schema (v{current_v}). \
             Update the binary first: `sudo virtues update`."
        )));
    }
    Ok(())
}

/// The largest migration id this binary ships — read from the EMBEDDED
/// migration set, so it can never drift from reality. (This replaced a
/// hand-bumped `KNOWN_MAX_MIGRATION` constant that was still at 9 while the
/// real set was at 49 — the exact silent-drift failure a derived value
/// cannot have. Works cold: the embedded set needs no DB connection.)
fn current_migration_max() -> Option<u64> {
    crate::database::embedded_migration_max().map(|v| v as u64)
}

fn verify_sha256(staging: &Path, artifacts: &[Artifact]) -> Result<(), crate::Error> {
    println!("→ verifying sha256 of {} artifact(s)…", artifacts.len());
    for art in artifacts {
        // Streamed, not slurped. Verification runs over every artifact in the
        // archive — the database dump included — and reading each one into
        // memory in full to hash it put the peak footprint of a *restore* at the
        // size of its largest member.
        let read = open_staged(&staging.join(&art.path)).and_then(super::backup::digest);
        let got = read
            .map_err(|e| crate::Error::Other(format!("read artifact {}: {e}", art.path)))?;
        check_artifact(art, &got)?;
    }
    Ok(())
}

/// Compare one artifact with the length and sha256 read for it
/// (`backup::digest`). Restore and `--verify` both decide here.
fn check_artifact(art: &Artifact, (len, sha256): &(u64, String)) -> Result<(), crate::Error> {
    if *len != art.size_bytes {
        return Err(crate::Error::Other(format!(
            "{} size mismatch (manifest {}, actual {len})",
            art.path, art.size_bytes,
        )));
    }
    if *sha256 != art.sha256 {
        return Err(crate::Error::Other(format!(
            "{} sha256 mismatch — backup is corrupt or modified",
            art.path
        )));
    }
    Ok(())
}

fn pg_restore(dump: &Path, database_url: &str) -> Result<(), crate::Error> {
    // Runs as `virtues`, not root. Restore requires root — it stops the unit,
    // writes the env file, and hands directories back — and is deliberately
    // absent from main.rs's DB_COMMANDS re-exec list. So an inherited
    // pg_restore authenticates to a peer-auth cluster as `root` and is refused
    // outright. This is why restore had never once completed on a real box.
    //
    // The dump goes in on stdin, opened here by root. The stage stays root's
    // and 0700, so the service user is never handed a path into it, and a
    // link in its place is refused (`open_staged`). sudo passes a redirected
    // stdin through with `use_pty` on, and through a pipe when it logs input,
    // which pg_restore reads in order.
    let input = open_staged(dump)
        .map_err(|e| crate::Error::Other(format!("open {}: {e}", dump.display())))?;

    // Drop + recreate the schema cleanly. `--clean --if-exists` makes the
    // pg_restore drop all existing objects before recreating. `--no-owner`
    // + `--no-acl` skip privilege replays that would fail in a peer-auth
    // setup.
    let out = db_command("pg_restore")
        .arg("--clean")
        .arg("--if-exists")
        .arg("--no-owner")
        .arg("--no-acl")
        .arg("-d")
        .arg(database_url)
        .stdin(input)
        .output()
        .map_err(|e| crate::Error::Other(format!("invoke pg_restore: {e}")))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.trim().is_empty() {
        eprint!("{stderr}");
    }
    if out.status.success() {
        return Ok(());
    }

    // `--clean` emits DROP EXTENSION and COMMENT ON EXTENSION for pgvector,
    // which the `virtues` role cannot execute: the extension was installed by a
    // superuser, and a role does not own an extension it did not create. Those
    // statements are cosmetic — the extension already exists and is left
    // untouched — but pg_restore exits non-zero for ANY skipped object. So a
    // restore that had in fact succeeded completely reported failure and told
    // the operator to leave the service stopped, which is a worse outcome than
    // the thing it was warning about.
    //
    // pg_restore continues past errors and prints the total at the end. If that
    // total is exactly the number of extension-ownership complaints, nothing
    // else was skipped and the data is whole. Any other error stays fatal.
    let reported: Option<usize> = stderr.lines().find_map(|l| {
        l.rsplit_once("errors ignored on restore: ")
            .and_then(|(_, n)| n.trim().parse().ok())
    });
    let extension_only = stderr.matches("must be owner of extension").count();
    if extension_only > 0 && reported == Some(extension_only) {
        eprintln!(
            "note: {extension_only} statement(s) about database extensions were \
             skipped — those are owned by the cluster superuser rather than by \
             `virtues`, and the extensions themselves are untouched. Everything \
             else restored."
        );
        return Ok(());
    }

    Err(crate::Error::Other(format!(
        "pg_restore exited {}; backup not fully restored. \
         Service should remain stopped until the cause is fixed.",
        out.status
    )))
}

// ─── Tar extraction + copy helpers ─────────────────────────────────────────

/// Every age v1 file starts with this, armored or not.
const AGE_MAGIC: &[u8] = b"age-encryption.org/v1";

/// Open the archive, decrypting it when it is encrypted.
///
/// Sniffed rather than assumed from the filename, for two reasons: archives
/// written before encryption existed must still restore, and an operator who
/// renames a file should not thereby change how it is read.
fn open_archive(
    archive: &Path,
    identity: Option<&Keys>,
) -> Result<Box<dyn Read>, crate::Error> {
    let mut file = File::open(archive)
        .map_err(|e| crate::Error::Other(format!("open {}: {e}", archive.display())))?;
    let mut magic = [0u8; AGE_MAGIC.len()];
    let n = read_up_to(&mut file, &mut magic)?;
    file.rewind()
        .map_err(|e| crate::Error::Other(format!("rewind {}: {e}", archive.display())))?;

    if n < AGE_MAGIC.len() || magic != AGE_MAGIC {
        // Plaintext archive from before encryption landed.
        return Ok(Box::new(file));
    }
    let Some(identity) = identity else {
        return Err(crate::Error::Other(format!(
            "{} is encrypted and no key was given. Pass --key-file <path> with the \
             recovery key printed when this box took its first backup. The box does \
             not hold it — that is deliberate, and it is why a stolen box cannot \
             read this archive.",
            archive.display()
        )));
    };
    let decryptor = age::Decryptor::new(file)
        .map_err(|e| crate::Error::Other(format!("reading age header: {e}")))?;
    let reader = decryptor
        .decrypt(identity.iter())
        .map_err(|e| {
            crate::Error::Other(format!(
                "could not decrypt {} ({e}). This key does not match the archive — \
                 a box that re-minted its recipient cannot open archives written \
                 before that.",
                archive.display()
            ))
        })?;
    Ok(Box::new(reader))
}

/// `Read::read` may return short; fill as much of `buf` as the file has.
fn read_up_to(f: &mut File, buf: &mut [u8]) -> Result<usize, crate::Error> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = f
            .read(&mut buf[filled..])
            .map_err(|e| crate::Error::Other(format!("read: {e}")))?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(filled)
}

/// The recovery keys a `--key-file` holds: one or more, of either kind.
///
/// More than one because a box that ran `virtues backup --rotate-key` has
/// archives under its old key and its new one, and a volume restore may need
/// both in one run (a full archive from before the rotation, increments after
/// it). age tries each key on each archive.
pub(crate) struct Keys(Vec<Box<dyn age::Identity + Send + Sync>>);

impl Keys {
    fn iter(&self) -> impl Iterator<Item = &dyn age::Identity> {
        self.0.iter().map(|k| k.as_ref() as &dyn age::Identity)
    }

    /// One key line: `AGE-SECRET-KEY-PQ-1…` (post-quantum, what `--init-key`
    /// mints) or `AGE-SECRET-KEY-1…` (X25519, minted before 2026-12-07).
    fn parse_line(line: &str) -> Result<Box<dyn age::Identity + Send + Sync>, &'static str> {
        // A key typed off paper may come back in lower case. bech32 means the
        // same thing in either case as long as it is uniform, but age's parsers
        // take only the canonical upper case, so read it as that.
        let line = line.to_ascii_uppercase();
        if line.starts_with("AGE-SECRET-KEY-PQ-1") {
            line.parse::<age::pq::Identity>().map(|k| Box::new(k) as _)
        } else {
            line.parse::<age::x25519::Identity>().map(|k| Box::new(k) as _)
        }
    }
}

impl From<age::x25519::Identity> for Keys {
    fn from(k: age::x25519::Identity) -> Self {
        Self(vec![Box::new(k)])
    }
}

impl From<age::pq::Identity> for Keys {
    fn from(k: age::pq::Identity) -> Self {
        Self(vec![Box::new(k)])
    }
}

/// Read the recovery keys from a file. Whitespace-tolerant, because they will
/// have been copied out of a password manager or typed off paper. Every line
/// that is not blank or a `#` comment must be a key: a line that is not one is
/// refused, rather than skipped, so a typo cannot leave a key silently unread.
/// Errors name the line number, never its text, which is a secret.
fn read_keys(path: &Path) -> Result<Keys, crate::Error> {
    let text = fs::read_to_string(path)
        .map_err(|e| crate::Error::Other(format!("read key file {}: {e}", path.display())))?;
    let mut keys = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        keys.push(Keys::parse_line(line).map_err(|e| {
            crate::Error::Other(format!(
                "line {} of {} is not a valid age recovery key ({e}) — expected one \
                 starting AGE-SECRET-KEY-PQ-1 or AGE-SECRET-KEY-1",
                n + 1,
                path.display()
            ))
        })?);
    }
    if keys.is_empty() {
        return Err(crate::Error::Other(format!("{} contains no key", path.display())));
    }
    Ok(Keys(keys))
}

/// Unpack an archive into a stage: its regular files, each at the path the
/// manifest names it by ([`unpacked_path`]), with the folders those paths
/// need.
///
/// Restore runs as root, so it makes no link, hard link or device from an
/// archive. `virtues backup` writes only regular files, and the service user,
/// which writes every backup, could write an archive of its own with a link
/// to a file of root's in it for `move_tree` to follow. Any other member is
/// skipped, as `verify` skips it, so a manifest that names one fails its
/// digest check.
///
/// Files are dated by the restore, as copies are: the archive's headers carry
/// no real time, and `move_tree` renames files into place, which keeps the
/// time a file has.
fn extract_into(reader: Box<dyn Read>, dest: &Path) -> Result<(), crate::Error> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    let mut tar = tar::Archive::new(GzDecoder::new(reader));
    let unpack_err = |e: std::io::Error| crate::Error::Other(format!("tar unpack: {e}"));
    for entry in tar.entries().map_err(unpack_err)? {
        let mut entry = entry.map_err(unpack_err)?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            continue;
        }
        let Some(rel) = unpacked_path(&entry.path().map_err(unpack_err)?) else {
            continue;
        };
        if !kind.is_file() {
            eprintln!(
                "warning: skipped {rel} in the archive. It is not a regular file, and \
                 restore unpacks only regular files."
            );
            continue;
        }
        let path = dest.join(&rel);
        if let Some(parent) = path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)
                .map_err(unpack_err)?;
        }
        // A later member with the same path replaces an earlier one, as
        // `verify` counts it.
        let _ = fs::remove_file(&path);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(&path)
            .map_err(unpack_err)?;
        std::io::copy(&mut entry, &mut file).map_err(unpack_err)?;
        let mode = entry.header().mode().map_err(unpack_err)? & 0o777;
        file.set_permissions(fs::Permissions::from_mode(mode))
            .map_err(unpack_err)?;
    }
    Ok(())
}

/// `chown -R <service user>:<service user> <dir>`. Shells out to match how the
/// installer does the same job; a pure-Rust walk would need the uid/gid lookup
/// anyway.
pub(crate) fn give_to_service_user(dir: &Path) {
    let user = crate::install_manifest::service_user();
    let owner = crate::install_manifest::service_owner();
    let out = Command::new("chown")
        .arg("-R")
        .arg(&owner)
        .arg(dir)
        .output();
    match out {
        Ok(o) if o.status.success() => {
            println!("→ handed {} back to the {user} user", dir.display());
        }
        Ok(o) => eprintln!(
            "warning: could not chown {} ({}). The service runs as `{user}` and \
             will not be able to write there. Fix with:\n    sudo chown -R {owner} {}",
            dir.display(),
            String::from_utf8_lossy(&o.stderr).trim(),
            dir.display()
        ),
        Err(e) => eprintln!(
            "warning: could not run chown on {dir:?} ({e}). Fix with:\n    \
             sudo chown -R {owner} {}",
            dir.display()
        ),
    }
}

/// Move a staged tree into place, file by file.
///
/// A rename when the stage and the target share a filesystem, which they
/// usually do now that the stage is on the box's own disk: the restore then
/// needs room for one copy of the lake, not two. A copy when they do not, as
/// for a lake on a disk of its own. Either way the stage is deleted after.
///
/// Each entry is taken for what it is, never for what it points to. Restore
/// runs as root, and following a link to a folder would rename root's files
/// out of it into the lake, which then goes to the service user. Restore makes
/// no links when it unpacks (`extract_into`), so a link here means something
/// changed the stage, and the move stops there.
fn move_tree(src: &Path, dst: &Path) -> Result<(), crate::Error> {
    fs::create_dir_all(dst)
        .map_err(|e| crate::Error::Other(format!("mkdir {}: {e}", dst.display())))?;
    for entry in fs::read_dir(src)
        .map_err(|e| crate::Error::Other(format!("read {}: {e}", src.display())))?
    {
        let entry = entry.map_err(|e| crate::Error::Other(format!("dir entry: {e}")))?;
        let path = entry.path();
        let dest = dst.join(entry.file_name());
        let kind = entry
            .file_type()
            .map_err(|e| crate::Error::Other(format!("stat {}: {e}", path.display())))?;
        if kind.is_dir() {
            move_tree(&path, &dest)?;
            continue;
        }
        if !kind.is_file() {
            return Err(crate::Error::Other(format!(
                "{} in the restore's stage is not a regular file or a folder, so \
                 restore stopped without following it. Something changed the stage \
                 while restore was running. Run the restore again.",
                path.display()
            )));
        }
        match fs::rename(&path, &dest) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                copy_staged(&path, &dest)
                    .map_err(|e| crate::Error::Other(format!("copy {}: {e}", path.display())))?;
            }
            Err(e) => {
                return Err(crate::Error::Other(format!("move {}: {e}", path.display())));
            }
        }
    }
    Ok(())
}

/// Copy one staged file to `dest`, for a move between disks. A link at either
/// end is refused, never followed.
fn copy_staged(src: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut from = open_staged(src)?;
    let mut to = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dest)?;
    std::io::copy(&mut from, &mut to)?;
    to.set_permissions(from.metadata()?.permissions())
}

/// The round-trip drill.
///
/// Backup and restore had no test coverage of any kind: no unit tests, and no
/// integration test referencing either command. That is the worst possible
/// place to have none, because the failure is silent by construction — a broken
/// backup reports success, and you learn otherwise at restore, which is the one
/// moment you cannot afford to.
///
/// So this exercises the real functions, not a reimplementation: seed a box,
/// `backup::write_archive`, destroy the state, run the actual manifest gates,
/// `apply`, and assert the bytes came back.
///
/// Requires a live Postgres (`#[sqlx::test]` provisions a scratch DB and applies
/// `migrations/`; set `DATABASE_URL`) and `pg_dump`/`pg_restore` on PATH. Missing
/// tools panic rather than skip: a drill that quietly passes when it did not run
/// is the same false comfort this test exists to remove.
#[cfg(test)]
mod drill {
    use super::*;
    use std::process::Command as Cmd;

    /// Rebuild a URL for the scratch database `#[sqlx::test]` made for us.
    ///
    /// `pg_dump` and `pg_restore` are separate processes, so they need a URL
    /// rather than the pool. Swapping the database component of `DATABASE_URL`
    /// keeps whatever credentials the test environment uses, which reconstructing
    /// from `PgConnectOptions` would drop (it does not expose the password).
    fn scratch_url(pool: &sqlx::PgPool) -> String {
        let base =
            std::env::var("DATABASE_URL").expect("DATABASE_URL must be set to run the drill");
        let base = base.split('?').next().unwrap().to_string();
        let db = pool
            .connect_options()
            .get_database()
            .expect("scratch database name")
            .to_string();
        let (prefix, _) = base
            .rsplit_once('/')
            .expect("DATABASE_URL with a database path");
        format!("{prefix}/{db}")
    }

    fn require_pg_tools() {
        for tool in ["pg_dump", "pg_restore"] {
            let ok = Cmd::new(tool).arg("--version").output().is_ok();
            assert!(ok, "{tool} must be on PATH to run the backup drill");
        }
    }

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("virtues-drill-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    fn write(path: &Path, contents: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// An invented box key, base64 of 32 equal bytes.
    fn key(byte: u8) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode([byte; 32])
    }

    fn seal(key_b64: &str, value: &str) -> String {
        virtues_helpers::crypto::TokenEncryptor::from_base64_key(key_b64)
            .unwrap()
            .encrypt(value)
            .unwrap()
    }

    /// Everything in `dir` but `keep`. A backup or a verify must leave nothing
    /// beside the archive: that folder is often the backup drive.
    fn beside(dir: &Path, keep: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path() != keep)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn round_trip_restores_database_lake_skills_and_env(pool: sqlx::PgPool) {
        require_pg_tools();
        let url = scratch_url(&pool);
        let root = scratch_dir("state");

        // ── A box with something worth losing ────────────────────────────────
        let lake = root.join("lake");
        let skills = root.join("skills");
        let env_file = root.join("virtues.env");
        // `streams/` is also what `assert_replaceable_lake` looks for, so this
        // doubles as coverage that a real lake passes the guard.
        write(&lake.join("streams/ios/records_deadbeef.jsonl"), "{\"v\":1}\n");
        // Deep nesting matters: the archive no longer carries directory
        // entries, only files, so every intermediate directory has to be
        // reconstructed from the member path on extract.
        write(
            &lake.join("streams/ios/date=2026-07-25/nested/deep.jsonl"),
            "{\"deep\":true}\n",
        );
        // Binary, and containing bytes that a text-mode path would mangle.
        let blob: Vec<u8> = (0u8..=255).collect();
        fs::create_dir_all(lake.join("media/ios")).unwrap();
        fs::write(lake.join("media/ios/clip.bin"), &blob).unwrap();
        write(&skills.join("user/drill/manifest.json"), "{\"name\":\"drill\"}");
        let box_key = key(7);
        write(&env_file, &format!("VIRTUES_ENCRYPTION_KEY={box_key}\n"));
        sqlx::query(
            "INSERT INTO credentials (id, key, name, status, secrets_ciphertext) \
             VALUES ($1, 'ios', 'drill', 'active', $2)",
        )
        .bind("cred_drill")
        .bind(seal(&box_key, "{\"token\":\"invented\"}"))
        .execute(&pool)
        .await
        .expect("seed credential");

        // ── Back it up ───────────────────────────────────────────────────────
        let sources = crate::cli::backup::Sources {
            database_url: url.clone(),
            lake: lake.clone(),
            skills: skills.clone(),
            env_file: Some(env_file.clone()),
        };
        // A throwaway keypair standing in for the box's. The test holds the
        // secret half; production never does.
        let identity = age::pq::Identity::generate();
        let archive = scratch_dir("out").join("backup.tar.gz.age");
        // A stage an earlier release left beside its output, with a dump in it.
        let legacy = archive.with_file_name(".virtues-backup-stage-20260101T000000");
        write(&legacy.join("virtues.dump"), "PGDMP");
        crate::cli::backup::write_archive(
            &pool,
            Some(archive.clone()),
            false,
            &sources,
            &identity.to_public().into(),
            true,
        )
        .await
        .expect("backup");
        assert!(archive.exists(), "archive was not written");
        assert_eq!(
            beside(archive.parent().unwrap(), &archive),
            Vec::<String>::new(),
            "the backup left something beside its archive"
        );

        // Encrypted at rest: the plaintext key we seeded must not be findable
        // by scanning the bytes on disk.
        let raw = fs::read(&archive).unwrap();
        assert!(
            raw.starts_with(b"age-encryption.org/v1"),
            "archive is not age-encrypted"
        );
        assert!(
            !raw.windows(box_key.len()).any(|w| w == box_key.as_bytes()),
            "the encryption key appears in cleartext inside the archive"
        );
        // And it must not open without the key.
        assert!(
            open_archive(&archive, None).is_err(),
            "an encrypted archive opened with no key"
        );

        // ── Lose it ──────────────────────────────────────────────────────────
        sqlx::query("DELETE FROM credentials WHERE id = 'cred_drill'")
            .execute(&pool)
            .await
            .unwrap();
        fs::remove_dir_all(&lake).unwrap();
        fs::remove_dir_all(&skills).unwrap();
        fs::remove_file(&env_file).unwrap();

        // ── Restore, through the real gates ──────────────────────────────────
        let stage = open_stage("restore").expect("stage");
        assert!(
            !stage.path().starts_with(archive.parent().unwrap()),
            "restore staged beside the archive"
        );
        let staging = stage.within();
        let staging = staging.as_path();
        extract_into(
            open_archive(&archive, Some(&identity.clone().into())).expect("decrypt"),
            staging,
        )
        .expect("extract");
        let manifest = read_manifest(staging).expect("manifest");
        check_schema_compatible(&manifest).expect("schema gate");
        verify_sha256(staging, &manifest.artifacts).expect("digest gate");
        assert!(
            !manifest.artifacts.is_empty(),
            "manifest recorded no artifacts, so the digest gate proved nothing"
        );

        let targets = Targets {
            database_url: url,
            lake: lake.clone(),
            skills: skills.clone(),
            env_file: env_file.clone(),
        };
        apply(staging, &targets).expect("restore");
        assert!(
            !staging.join("lake/streams/ios/records_deadbeef.jsonl").exists(),
            "the lake was copied out of the stage rather than moved"
        );
        drop(stage);
        check_restored_key(&targets).expect("the restored key opens the restored table");

        // The same database under another key is the failure the check exists
        // for: it must fail, and say how many it tried.
        let real = fs::read_to_string(&env_file).unwrap();
        write(&env_file, &format!("VIRTUES_ENCRYPTION_KEY={}\n", key(8)));
        let err = check_restored_key(&targets).expect_err("a wrong key passed the check");
        assert!(format!("{err}").contains("the one saved secret"), "{err}");
        // Putting the right file back changes the key again, so the logins
        // derived from it have to be reset with it.
        assert!(format!("{err}").contains("sudo virtues migrate"), "{err}");
        write(&env_file, "DATABASE_URL=postgres:///virtues\n");
        let err = check_restored_key(&targets).expect_err("a missing key passed the check");
        assert!(format!("{err}").contains("has no VIRTUES_ENCRYPTION_KEY"), "{err}");
        write(&env_file, &real);

        // ── Assert it came back ──────────────────────────────────────────────
        let (name,): (String,) = sqlx::query_as("SELECT name FROM credentials WHERE id = $1")
            .bind("cred_drill")
            .fetch_one(&pool)
            .await
            .expect("credential row did not survive the round trip");
        assert_eq!(name, "drill");

        assert_eq!(
            fs::read_to_string(lake.join("streams/ios/records_deadbeef.jsonl")).unwrap(),
            "{\"v\":1}\n",
            "lake bytes differ after restore"
        );
        assert_eq!(
            fs::read_to_string(lake.join("streams/ios/date=2026-07-25/nested/deep.jsonl")).unwrap(),
            "{\"deep\":true}\n",
            "a deeply nested lake file did not survive — intermediate directories \
             are reconstructed from member paths, not from directory entries"
        );
        assert_eq!(
            fs::read(lake.join("media/ios/clip.bin")).unwrap(),
            blob,
            "binary lake content differs after restore"
        );
        assert_eq!(
            fs::read_to_string(skills.join("user/drill/manifest.json")).unwrap(),
            "{\"name\":\"drill\"}",
            "skill state differs after restore"
        );
        assert!(
            fs::read_to_string(&env_file).unwrap().contains(&box_key),
            "env file (and therefore the encryption key) did not survive"
        );

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(archive.parent().unwrap());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn verify_accepts_a_good_archive_and_rejects_a_damaged_one(pool: sqlx::PgPool) {
        require_pg_tools();
        let url = scratch_url(&pool);
        let root = scratch_dir("verify");
        let lake = root.join("lake");
        let env_file = root.join("virtues.env");
        write(&env_file, "VIRTUES_ENCRYPTION_KEY=k\n");
        write(&lake.join("streams/x.jsonl"), "payload");

        let identity = age::pq::Identity::generate();
        let key_path = root.join("key.txt");
        {
            use age::secrecy::ExposeSecret;
            fs::write(&key_path, identity.to_string().expose_secret()).unwrap();
        }
        let archive = scratch_dir("verify-out").join("a.tar.gz.age");
        crate::cli::backup::write_archive(
            &pool,
            Some(archive.clone()),
            false,
            &crate::cli::backup::Sources {
                database_url: url,
                lake,
                skills: root.join("skills"),
                env_file: Some(env_file),
            },
            &identity.to_public().into(),
            true,
        )
        .await
        .expect("backup");

        // A restore stage an earlier release left beside the archive, with
        // the box key in it.
        let legacy = archive.with_file_name(".virtues-restore-stage-20260101T000000");
        write(&legacy.join("env/virtues.env"), "VIRTUES_ENCRYPTION_KEY=invented\n");

        verify(archive.clone(), Some(key_path.clone()))
            .await
            .expect("a freshly written archive must verify");
        assert_eq!(
            beside(archive.parent().unwrap(), &archive),
            Vec::<String>::new(),
            "verify left something beside the archive"
        );

        // Without the key it cannot even be opened, let alone verified.
        assert!(verify(archive.clone(), None).await.is_err());

        // Flip bytes in the middle of the ciphertext. age authenticates the
        // stream, so this must fail — if it passed, verification would be
        // theatre.
        let mut bytes = fs::read(&archive).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0xFF;
        let damaged = archive.with_extension("damaged");
        fs::write(&damaged, &bytes).unwrap();
        assert!(
            verify(damaged, Some(key_path)).await.is_err(),
            "a corrupted archive verified clean"
        );

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(archive.parent().unwrap());
    }

    #[test]
    fn refuses_to_replace_a_directory_that_is_not_a_lake() {
        // The guard that stands between a mis-set STORAGE_PATH and someone's
        // home directory.
        let dir = scratch_dir("not-a-lake");
        write(&dir.join("thesis.pdf"), "important");
        assert!(assert_replaceable_lake(&dir).is_err());

        let lake = scratch_dir("real-lake");
        write(&lake.join("streams/ios/x.jsonl"), "{}");
        assert!(assert_replaceable_lake(&lake).is_ok());

        let empty = scratch_dir("empty");
        assert!(assert_replaceable_lake(&empty).is_ok(), "an empty lake is replaceable");
        assert!(
            assert_replaceable_lake(&empty.join("absent")).is_ok(),
            "an absent lake is created, not refused"
        );

        for d in [dir, lake, empty] {
            let _ = fs::remove_dir_all(d);
        }
    }

    /// A gzipped tar in memory with the given members, in order.
    fn tarball(members: &[(&str, &[u8])]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut builder = tar::Builder::new(gz);
        for (path, body) in members {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o600);
            // `set_path` refuses `..`, which a hand-made archive can still hold.
            header.as_gnu_mut().unwrap().name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_cksum();
            builder.append(&header, *body).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap()
    }

    fn artifact(path: &str, body: &[u8]) -> Artifact {
        let (size_bytes, sha256) = crate::cli::backup::digest(body).unwrap();
        Artifact { path: path.into(), size_bytes, sha256 }
    }

    fn manifest_json(artifacts: Vec<Artifact>) -> Vec<u8> {
        serde_json::to_vec(&Manifest {
            manifest_version: 1,
            binary_version: "0.0.0".into(),
            schema_version: "1".into(),
            created_at: "2026-10-27T04:00:00Z".into(),
            distro: None,
            artifacts,
        })
        .unwrap()
    }

    #[test]
    fn verify_reads_members_from_the_stream_as_restore_would_unpack_them() {
        let dump: &[u8] = b"PGDMP invented";
        let manifest = manifest_json(vec![artifact("db/virtues.dump", dump)]);
        // A leading `./` is dropped by restore's unpack, so it is here too.
        let archive = tarball(&[("./db/virtues.dump", dump), ("manifest.json", &manifest)]);
        let (read, members) = digest_members(Box::new(std::io::Cursor::new(archive))).unwrap();
        assert_eq!(read.artifacts.len(), 1);
        let got = members.get("db/virtues.dump").expect("the member was not read");
        check_artifact(&read.artifacts[0], got).expect("an intact member failed its check");

        // Restore's unpack skips a member with `..` in its path, so it cannot
        // satisfy the manifest here either.
        let manifest = manifest_json(vec![artifact("../db/virtues.dump", dump)]);
        let archive = tarball(&[("../db/virtues.dump", dump), ("manifest.json", &manifest)]);
        let (read, members) = digest_members(Box::new(std::io::Cursor::new(archive))).unwrap();
        assert!(members.is_empty(), "a member restore would skip was read: {members:?}");
        assert!(!read.artifacts.is_empty());

        // A changed member fails the same check restore uses.
        let manifest = manifest_json(vec![artifact("db/virtues.dump", dump)]);
        let archive = tarball(&[("db/virtues.dump", b"PGDMP changed"), ("manifest.json", &manifest)]);
        let (read, members) = digest_members(Box::new(std::io::Cursor::new(archive))).unwrap();
        assert!(check_artifact(&read.artifacts[0], &members["db/virtues.dump"]).is_err());

        // No manifest, nothing to check against.
        let archive = tarball(&[("db/virtues.dump", dump)]);
        let err = digest_members(Box::new(std::io::Cursor::new(archive))).unwrap_err();
        assert!(err.to_string().contains("no manifest"), "{err}");
    }

    /// A stage with links where restore expects files and folders, as code
    /// running as the service user could leave one. Root must stop at every
    /// link: nothing outside the stage may be read, moved or copied.
    #[test]
    fn restore_never_follows_a_link_in_its_stage() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        // Root's own files, which the service user must never be handed.
        let outside = dir.path().join("root-only");
        write(&outside.join("folder/id_invented"), "invented secret");
        write(&outside.join("file"), "VIRTUES_ENCRYPTION_KEY=invented-root-key\n");
        let untouched = |why: &str| {
            assert_eq!(
                fs::read_to_string(outside.join("folder/id_invented")).unwrap(),
                "invented secret",
                "{why}"
            );
            assert_eq!(
                fs::read_to_string(outside.join("file")).unwrap(),
                "VIRTUES_ENCRYPTION_KEY=invented-root-key\n",
                "{why}"
            );
        };

        // A link to a folder: following it would rename root's files out.
        let stage = dir.path().join("stage-a");
        write(&stage.join("lake/streams/kept.jsonl"), "{}");
        symlink(outside.join("folder"), stage.join("lake/streams/linked")).unwrap();
        let lake = dir.path().join("lake-a");
        let err = move_tree(&stage.join("lake"), &lake).expect_err("moved through a folder link");
        assert!(err.to_string().contains("not a regular file or a folder"), "{err}");
        untouched("a folder link was followed");
        assert!(!lake.join("streams/linked/id_invented").exists());

        // A link to a file: following it would copy root's file into the lake.
        let stage = dir.path().join("stage-b");
        fs::create_dir(&stage).unwrap();
        symlink(outside.join("file"), stage.join("lake-file")).unwrap();
        let lake = dir.path().join("lake-b");
        assert!(move_tree(&stage, &lake).is_err(), "moved a file link");
        assert!(fs::symlink_metadata(lake.join("lake-file")).is_err());
        // The copy a move between disks makes refuses it too.
        assert!(copy_staged(&stage.join("lake-file"), &lake.join("copied")).is_err());
        assert!(!lake.join("copied").exists());
        untouched("a file link was followed");

        // The env file, the manifest, an artifact and the dump: each read
        // root makes in the stage refuses a link.
        let stage = dir.path().join("stage-c");
        fs::create_dir_all(stage.join("env")).unwrap();
        fs::create_dir_all(stage.join("db")).unwrap();
        for name in ["env/virtues.env", "manifest.json", "db/virtues.dump"] {
            symlink(outside.join("file"), stage.join(name)).unwrap();
        }
        let env_file = dir.path().join("data/virtues.env");
        write(&env_file, "VIRTUES_ENCRYPTION_KEY=this-box\n");
        let targets = Targets {
            database_url: "postgres://invalid.invalid/none".into(),
            lake: dir.path().join("data/lake"),
            skills: dir.path().join("data/skills"),
            env_file: env_file.clone(),
        };
        assert!(apply(&stage, &targets).is_err(), "apply read a linked env file");
        assert_eq!(fs::read_to_string(&env_file).unwrap(), "VIRTUES_ENCRYPTION_KEY=this-box\n");
        assert!(read_manifest(&stage).is_err(), "read a linked manifest");
        let art = artifact("db/virtues.dump", b"VIRTUES_ENCRYPTION_KEY=invented-root-key\n");
        assert!(verify_sha256(&stage, &[art]).is_err(), "digested a linked artifact");
        assert!(open_staged(&stage.join("db/virtues.dump")).is_err(), "opened a linked dump");
        untouched("a read followed a link");

        // An archive with link members unpacks only its regular files.
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut builder = tar::Builder::new(gz);
        for (kind, name) in [
            (tar::EntryType::Symlink, "lake/linked"),
            (tar::EntryType::Link, "lake/hard"),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(kind);
            header.set_size(0);
            header.set_mode(0o600);
            builder
                .append_link(&mut header, name, outside.join("file"))
                .unwrap();
        }
        let mut header = tar::Header::new_gnu();
        header.set_size(2);
        header.set_mode(0o644);
        builder.append_data(&mut header, "lake/kept.jsonl", &b"{}"[..]).unwrap();
        let archive = builder.into_inner().unwrap().finish().unwrap();
        let stage = dir.path().join("stage-d");
        fs::create_dir(&stage).unwrap();
        extract_into(Box::new(std::io::Cursor::new(archive)), &stage).expect("extract");
        assert_eq!(fs::read_to_string(stage.join("lake/kept.jsonl")).unwrap(), "{}");
        for name in ["lake/linked", "lake/hard"] {
            assert!(fs::symlink_metadata(stage.join(name)).is_err(), "{name} was unpacked");
        }
        untouched("an archive's link was followed");
    }

    /// The lake's folder belongs to the service user, which can put a link
    /// where the lake goes, before restore recreates it or while it fills
    /// it. Restore never writes through the link.
    #[test]
    fn restore_fills_the_lake_it_made_and_never_a_link_at_its_path() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("root-only");
        write(&outside.join("id_invented"), "invented secret");
        let lake = dir.path().join("data/lake");
        fs::create_dir_all(lake.parent().unwrap()).unwrap();
        symlink(&outside, &lake).unwrap();

        // A link already at the path is removed, not followed.
        let target = Target::recreate(&lake, "lake").unwrap();
        assert!(fs::symlink_metadata(&lake).unwrap().is_dir(), "the link is still there");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);

        // Swapped after it was made: on Linux, the files still go into the
        // folder restore made. Elsewhere there is no service user, and the
        // path is used.
        let stage = dir.path().join("stage");
        write(&stage.join("streams/ios/x.jsonl"), "{}");
        let aside = dir.path().join("data/aside");
        if cfg!(target_os = "linux") {
            fs::rename(&lake, &aside).unwrap();
            symlink(&outside, &lake).unwrap();
        }
        move_tree(&stage, &target.within()).expect("move");
        drop(target);
        let made = if cfg!(target_os = "linux") { &aside } else { &lake };
        assert_eq!(fs::read_to_string(made.join("streams/ios/x.jsonl")).unwrap(), "{}");
        assert_eq!(fs::metadata(made).unwrap().permissions().mode() & 0o777, 0o755);
        let names: Vec<_> = fs::read_dir(&outside).unwrap().flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["id_invented"], "a file went through the link");
    }

    /// The env file's folder belongs to the service user, which can put a
    /// link where the file goes. Restore replaces the link.
    #[test]
    fn the_env_file_replaces_a_link_at_its_path() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = dir.path().join("elsewhere");
        write(&elsewhere, "not the env file\n");
        let env_file = dir.path().join("virtues.env");
        symlink(&elsewhere, &env_file).unwrap();

        write_env_file(&env_file, b"VIRTUES_ENCRYPTION_KEY=restored\n").unwrap();
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "not the env file\n");
        let meta = fs::symlink_metadata(&env_file).unwrap();
        assert!(meta.is_file(), "the link is still there");
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(
            fs::read_to_string(&env_file).unwrap(),
            "VIRTUES_ENCRYPTION_KEY=restored\n"
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "a temporary file was left");
    }

    #[test]
    fn the_key_check_reads_the_env_file_when_there_is_one_and_the_environment_otherwise() {
        let dir = scratch_dir("key-source");
        let env_file = dir.join("virtues.env");
        let shell = Some("from-the-environment=".to_string());

        // No file, as on a dev machine: the server's key is in its environment.
        let (key, source) = key_after_restore(&env_file, shell.clone());
        assert_eq!(key.as_deref(), Some("from-the-environment="));
        assert!(source.contains("there is no"), "{source}");
        assert_eq!(key_after_restore(&env_file, None).0, None);

        // A file: the server reads it, and the environment holds the key from
        // before the restore, so the environment is ignored.
        write(&env_file, "VIRTUES_ENCRYPTION_KEY=from-the-file=\n");
        let (key, source) = key_after_restore(&env_file, shell.clone());
        assert_eq!(key.as_deref(), Some("from-the-file="));
        assert_eq!(source, env_file.display().to_string());
        write(&env_file, "DATABASE_URL=postgres:///virtues\n");
        assert_eq!(key_after_restore(&env_file, shell).0, None);

        let _ = fs::remove_dir_all(&dir);
    }

    // ── Recovery keys: post-quantum, X25519, and both at once ──────────────

    /// One member, sealed to `recipient` by the real archive writer. Needs no
    /// database, so these run anywhere.
    fn sealed_archive(dir: &Path, name: &str, recipient: &crate::cli::backup::Recipient) -> PathBuf {
        let src = dir.join(format!("{name}.txt"));
        fs::write(&src, name).unwrap();
        let out = dir.join(format!("{name}.tar.gz.age"));
        crate::cli::backup::write_members(&[(src, format!("{name}.txt"))], &out, recipient, name)
            .expect("write archive");
        out
    }

    /// The member names inside an archive, read through `open_archive`.
    fn members(archive: &Path, keys: &Keys) -> Result<Vec<String>, crate::Error> {
        let gz = flate2::read::GzDecoder::new(open_archive(archive, Some(keys))?);
        let mut tar = tar::Archive::new(gz);
        Ok(tar
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned())
            .collect())
    }

    fn key_file(dir: &Path, text: &str) -> PathBuf {
        let path = dir.join("recovery.txt");
        fs::write(&path, text).unwrap();
        path
    }

    fn secret(k: &impl SecretText) -> String {
        k.secret()
    }

    trait SecretText {
        fn secret(&self) -> String;
    }

    impl SecretText for age::pq::Identity {
        fn secret(&self) -> String {
            use age::secrecy::ExposeSecret;
            self.to_string().expose_secret().to_string()
        }
    }

    impl SecretText for age::x25519::Identity {
        fn secret(&self) -> String {
            use age::secrecy::ExposeSecret;
            self.to_string().expose_secret().to_string()
        }
    }

    #[test]
    fn an_archive_sealed_to_an_x25519_key_still_opens() {
        // Every box minted before post-quantum keys wrote these.
        let dir = tempfile::tempdir().unwrap();
        let old = age::x25519::Identity::generate();
        let archive = sealed_archive(dir.path(), "before", &old.to_public().into());
        let keys = read_keys(&key_file(dir.path(), &secret(&old))).unwrap();
        assert!(members(&archive, &keys).unwrap().iter().any(|m| m == "before.txt"));
    }

    #[test]
    fn one_key_file_with_both_keys_opens_archives_from_before_and_after_a_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let old = age::x25519::Identity::generate();
        let new = age::pq::Identity::generate();
        let before = sealed_archive(dir.path(), "before", &old.to_public().into());
        let after = sealed_archive(dir.path(), "after", &new.to_public().into());

        // As an owner would keep it: a comment, a blank line, mixed order.
        let text = format!("# virtues backup keys\n\n{}\n  {}  \n", secret(&new), secret(&old));
        let keys = read_keys(&key_file(dir.path(), &text)).unwrap();
        assert_eq!(keys.0.len(), 2);
        assert!(members(&before, &keys).unwrap().iter().any(|m| m == "before.txt"));
        assert!(members(&after, &keys).unwrap().iter().any(|m| m == "after.txt"));
    }

    #[test]
    fn a_post_quantum_key_typed_in_lower_case_still_reads() {
        let dir = tempfile::tempdir().unwrap();
        let key = age::pq::Identity::generate();
        let archive = sealed_archive(dir.path(), "a", &key.to_public().into());
        let keys = read_keys(&key_file(dir.path(), &secret(&key).to_ascii_lowercase())).unwrap();
        assert!(members(&archive, &keys).is_ok());
    }

    #[test]
    fn the_wrong_key_is_refused_of_either_kind() {
        let dir = tempfile::tempdir().unwrap();
        let key = age::pq::Identity::generate();
        let archive = sealed_archive(dir.path(), "a", &key.to_public().into());
        let other_pq = Keys::from(age::pq::Identity::generate());
        let other_x = Keys::from(age::x25519::Identity::generate());
        assert!(members(&archive, &other_pq).is_err());
        assert!(members(&archive, &other_x).is_err());
    }

    #[test]
    fn a_bad_line_is_refused_by_number_without_echoing_it() {
        let dir = tempfile::tempdir().unwrap();
        let good = secret(&age::pq::Identity::generate());
        // A real key with one character dropped: the shape of a typo.
        let typo = secret(&age::pq::Identity::generate());
        let typo = &typo[..typo.len() - 1];
        let path = key_file(dir.path(), &format!("{good}\n{typo}\n"));
        let Err(e) = read_keys(&path) else { panic!("a damaged key was accepted") };
        let e = e.to_string();
        assert!(e.contains("line 2"), "{e}");
        assert!(!e.contains(typo) && !e.contains(&good), "the error printed a secret: {e}");
    }

    #[test]
    fn an_empty_key_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_keys(&key_file(dir.path(), "# nothing here\n\n")).is_err());
    }
}

/// `virtues restore --from-volume <path>`.
///
/// Takes a PATH, not a registered volume id, and that is the whole point. The
/// volume registry lives in `storage_volume` — inside the database being
/// restored — so on the scenario that matters most, a fresh box with an empty
/// database, there is no row to look up. The drive is physically present; the
/// operator can point at it.
///
/// It also has to work as root, which restore requires (it stops the unit,
/// writes the env file, drives pg_restore). `restore` is deliberately absent
/// from main.rs's DB_COMMANDS re-exec list, so on a peer-auth box a database
/// query from here authenticates as `root` and is refused outright.
async fn run_from_volume(
    path: &Path,
    identity: Option<&Keys>,
) -> Result<(), crate::Error> {
    let root = resolve_volume_root(path)?;
    let targets = Targets::from_env()?;
    preflight_database(&targets.database_url)?;
    super::backup::sweep_stale_stages();
    super::backup::sweep_legacy_stages(&root.join("archives"));

    println!();
    println!("⚠  About to overwrite live box state. Press Ctrl-C in 5s to abort.");
    std::thread::sleep(std::time::Duration::from_secs(5));

    apply_from_volume(&root, &targets, identity)?;
    for dir in [targets.lake.as_path(), targets.skills.as_path()] {
        if dir.is_dir() {
            give_to_service_user(dir);
        }
    }
    super::backup::end_changes();
    // `apply_from_volume` dropped its stages when it returned.
    repair_after_restore();
    check_restored_key(&targets)?;
    print_next_steps();
    Ok(())
}

/// Accept either the box directory itself or the mount point above it.
///
/// An operator restoring onto replacement hardware knows where they plugged the
/// drive in, not what the old box called itself, so pointing at `/mnt/backup`
/// has to work — or at minimum say exactly what to point at instead.
pub(crate) fn resolve_volume_root(path: &Path) -> Result<PathBuf, crate::Error> {
    if path.join("archives").is_dir() {
        return Ok(path.to_path_buf());
    }
    // One or two levels down: <mount>/virtues/<box>/archives.
    let mut found = Vec::new();
    for depth1 in read_dirs(path) {
        if depth1.join("archives").is_dir() {
            found.push(depth1.clone());
        }
        for depth2 in read_dirs(&depth1) {
            if depth2.join("archives").is_dir() {
                found.push(depth2);
            }
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(crate::Error::Other(format!(
            "no backups under {}. Expected an `archives/` directory, or a box \
             directory containing one. Is the drive mounted?",
            path.display()
        ))),
        _ => Err(crate::Error::Other(format!(
            "{} holds backups from more than one box; name the one to restore:\n{}",
            path.display(),
            found
                .iter()
                .map(|p| format!("    {}", p.display()))
                .collect::<Vec<_>>()
                .join("\n")
        ))),
    }
}

fn read_dirs(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

/// Restore from a backup volume: the newest full archive, then every increment.
///
/// A volume backup is not one file. The newest `full-*` carries the database,
/// skill state and env; the lake arrives as `lake-*` increments, each holding
/// the files that were new when it was written. Every increment is therefore
/// required — each file exists in exactly one — and they must be applied in
/// order so that a file is never shadowed by an older copy of itself.
///
/// A missing increment is a hole in the restored lake, and this cannot see
/// one: the drive keeps no list of the increments it should hold, so a deleted
/// one restores short with no warning. The manual says so.
pub(crate) fn apply_from_volume(
    root: &Path,
    targets: &Targets,
    identity: Option<&Keys>,
) -> Result<(), crate::Error> {
    let archives = root.join("archives");
    let (full, increments) = survey_volume(&archives)?;

    println!(
        "→ restoring from {} ({} increment(s))…",
        archives.display(),
        increments.len()
    );

    // Guard first, before anything destructive runs. A volume `full-*` carries
    // no `lake/` member (the lake arrives as increments), so `apply` never
    // reaches its own clearing branch and never runs this check — the volume
    // path has to do it itself.
    assert_replaceable_lake(&targets.lake)?;
    let mut everything = vec![full.clone()];
    everything.extend(increments.iter().cloned());
    ensure_room_to_unpack(&everything)?;

    // OPEN AND CHECK EVERY ARCHIVE BEFORE DESTROYING ANYTHING.
    //
    // A bad sector, a wrong key or a full disk while unpacking increment 3 of
    // 7 must leave the box as it was. So the full archive and every increment
    // are unpacked into stages on this server and checksummed first, and kept
    // for the moves below so the work is not repeated. An interrupt in this
    // part removes the stages and changes nothing.
    let full_stage = open_stage("restore")?;
    let full_staging = full_stage.within();
    extract_into(open_archive(&full, identity)?, &full_staging)?;
    let manifest = read_manifest(&full_staging)?;
    println!(
        "→ full archive: binary {}, schema {}, created {}",
        manifest.binary_version, manifest.schema_version, manifest.created_at
    );
    check_schema_compatible(&manifest)?;
    verify_sha256(&full_staging, &manifest.artifacts)?;

    println!("→ checking {} increment(s) before touching anything…", increments.len());
    let mut staged: Vec<(String, Stage)> = Vec::with_capacity(increments.len());
    for (n, inc) in increments.iter().enumerate() {
        let name = inc.file_name().unwrap_or_default().to_string_lossy().to_string();
        println!("   {}/{}: {name}", n + 1, increments.len());
        let stage = open_stage("restore")?;
        extract_into(open_archive(inc, identity)?, &stage.within())?;
        let manifest = read_manifest(&stage.within())?;
        verify_sha256(&stage.within(), &manifest.artifacts)?;
        staged.push((name, stage));
    }
    ensure_room_for_database(targets, &manifest)?;

    // Past this line is destructive. The full archive goes first: it replaces
    // the database and skill state wholesale, so increments moved in before
    // it would survive into a restore whose database does not describe them.
    super::backup::begin_changes()?;
    apply(&full_staging, targets)?;
    drop(full_stage);

    // Clear the lake explicitly. `apply` only does this when the archive it was
    // given contains a `lake/` member, which a volume full never does — so
    // without this a restore would MERGE the archived lake into whatever was
    // already on the box. Files belonging to no archive would survive, be
    // indistinguishable from restored ones, and quietly make the result
    // something other than the state that was backed up.
    let lake = Target::recreate(&targets.lake, "lake")?;
    for (n, (name, stage)) in staged.iter().enumerate() {
        println!("→ increment {}/{}: {name}", n + 1, staged.len());
        let staged_lake = stage.within().join("lake");
        if is_staged_dir(&staged_lake) {
            move_tree(&staged_lake, &lake.within())?;
        }
    }

    Ok(())
}

/// Newest `full-*` plus every `lake-*` in chronological order.
///
/// Increment filenames are UTC timestamps in a fixed-width format, so lexical
/// order is chronological order — no parsing, and no dependence on mtimes that a
/// copy between drives would not preserve.
fn survey_volume(archives: &Path) -> Result<(PathBuf, Vec<PathBuf>), crate::Error> {
    let mut fulls = Vec::new();
    let mut increments = Vec::new();
    let entries = fs::read_dir(archives).map_err(|e| {
        crate::Error::Other(format!(
            "{} is not a backup volume ({e}) — expected an archives/ directory",
            archives.display()
        ))
    })?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".partial") {
            // A run that died mid-write. Skipping is right: it is incomplete by
            // definition, and its contents are still recorded as unsent.
            eprintln!("warning: ignoring incomplete artifact {name}");
        } else if name.starts_with("full-") {
            fulls.push((name, entry.path()));
        } else if name.starts_with("lake-") {
            increments.push((name, entry.path()));
        }
    }
    fulls.sort();
    increments.sort();

    let full = fulls
        .pop()
        .map(|(_, p)| p)
        .ok_or_else(|| {
            crate::Error::Other(format!(
                "no full archive in {} — cannot restore a lake without the database \
                 that describes it",
                archives.display()
            ))
        })?;
    Ok((full, increments.into_iter().map(|(_, p)| p).collect()))
}

/// `virtues backup --verify <archive>` — prove an archive is readable without
/// restoring anything.
///
/// Decrypts the archive and hashes every member as it streams past, then
/// checks each one against the manifest, which is the last member. Nothing
/// it decrypts is written anywhere, so it needs no free space and leaves
/// nothing behind, on the backup drive or on this machine. It shares
/// `open_archive`, the manifest parse, `backup::digest` and `check_artifact`
/// with the restore path: a verifier that checked the archive its own way
/// could pass something restore would reject. Member paths are read the way
/// tar's unpack reads them for restore ([`unpacked_path`]).
pub async fn verify(
    archive: PathBuf,
    key_file: Option<PathBuf>,
) -> Result<(), crate::Error> {
    if !archive.exists() {
        return Err(crate::Error::Other(format!("{} not found", archive.display())));
    }
    let identity = key_file.as_deref().map(read_keys).transpose()?;
    println!("→ verifying {}…", archive.display());
    sweep_stages_near(&archive);

    let (manifest, members) = digest_members(open_archive(&archive, identity.as_ref())?)?;
    println!(
        "→ manifest: binary {}, schema {}, created {}",
        manifest.binary_version, manifest.schema_version, manifest.created_at
    );
    println!("→ verifying sha256 of {} artifact(s)…", manifest.artifacts.len());
    for art in &manifest.artifacts {
        let got = members.get(&art.path).ok_or_else(|| {
            crate::Error::Other(format!("read artifact {}: not in the archive", art.path))
        })?;
        check_artifact(art, got)?;
    }

    let total: u64 = manifest.artifacts.iter().map(|a| a.size_bytes).sum();
    println!(
        "✓ {} member(s), {:.1} MB, all digests match",
        manifest.artifacts.len(),
        total as f64 / (1024.0 * 1024.0)
    );
    // Says nothing about whether the CONTENTS restore cleanly — that is what the
    // round-trip drill is for. This proves the bytes are intact and readable,
    // which is the failure mode an unattended backup actually has.
    Ok(())
}

/// The length and sha256 of each member, by the path it unpacks to.
type MemberDigests = std::collections::HashMap<String, (u64, String)>;

/// The manifest and the length and sha256 of every regular file in an
/// archive, read in one pass without writing anything.
fn digest_members(reader: Box<dyn Read>) -> Result<(Manifest, MemberDigests), crate::Error> {
    let mut tar = tar::Archive::new(GzDecoder::new(reader));
    let read_err = |e: std::io::Error| crate::Error::Other(format!("read archive: {e}"));
    let mut members = MemberDigests::new();
    let mut manifest = None;
    for entry in tar.entries().map_err(read_err)? {
        let mut entry = entry.map_err(read_err)?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let Some(path) = unpacked_path(&entry.path().map_err(read_err)?) else {
            continue; // restore's unpack skips it too
        };
        if path == "manifest.json" {
            let mut raw = Vec::new();
            entry.read_to_end(&mut raw).map_err(read_err)?;
            manifest = Some(parse_manifest(&raw)?);
        } else {
            let got = super::backup::digest(&mut entry)
                .map_err(|e| crate::Error::Other(format!("read artifact {path}: {e}")))?;
            members.insert(path, got);
        }
    }
    let manifest = manifest
        .ok_or_else(|| crate::Error::Other("read manifest: the archive has no manifest.json".into()))?;
    Ok((manifest, members))
}

/// The path a tar member lands at under the stage when restore unpacks it,
/// as the manifest names it: leading `/` and `.` parts dropped. `None` for a
/// member with a `..` part, which tar's unpack skips.
fn unpacked_path(path: &Path) -> Option<String> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(p) => out.push(p),
            Component::ParentDir => return None,
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    let out = out.to_string_lossy().into_owned();
    (!out.is_empty()).then_some(out)
}
