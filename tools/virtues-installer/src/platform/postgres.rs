//! The Postgres 18 with pgvector our release bundles, which every new
//! install runs, on Linux and on macOS alike. A Linux box installed before
//! it keeps the distro's Postgres (`linux::choose_postgres`).
//!
//! The layout is the same shape on both:
//!
//! - **Programs** in `<prefix>/share/virtues/postgres/18`, unpacked from
//!   `virtues-postgres-18-<arch>-<os>.tar.gz`, owned by root. They sit
//!   outside the release slots, so a release flip never changes the Postgres
//!   under a cluster, and the next major can go beside this one for
//!   `pg_upgrade`.
//! - **Its own root** (`Layout::postgres_root`), outside the server's state
//!   root, owned by the Postgres account (`Layout::postgres_user`): the
//!   cluster in `data` (0700) and the socket in `run`. The root and `run`
//!   are 0711: any account may reach the socket by name and none may list
//!   either folder, as with the distro's world-reachable `/run/postgresql`.
//!   Core's sandbox runs as an account of its own and binds `run` into the
//!   runs it allows. `pg_hba.conf` decides who logs in.
//! - **Socket only**, no TCP listener, so it never competes with a Postgres
//!   the person already runs.
//! - **Access.** The superuser is the role initdb names after the Postgres
//!   account, reached by that account alone (peer auth). The installer and
//!   core's root commands run as that account for admin work
//!   (`database::cluster` in core). The server's account is the role
//!   `virtues` (peer auth through the ident map), which is no superuser.
//!   Postgres runs as its own account, so the server's account cannot edit
//!   `pg_hba.conf` to give itself more.
//!
//! The service manager's part (a systemd unit, a LaunchDaemon) stays with
//! each backend. Everything else is here.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};

use tokio::process::Command;

use super::shell::{
    as_user, command, ensure_dir, owner, read_private, refuse_link, remove_if_present, run_quiet, strings, succeeds,
    write_private, Owner,
};
use crate::config::{InstallConfig, PostgresSource};
use crate::steps::run_step;
use crate::{download, install, ui};

/// The Postgres major the release bundles.
pub(crate) const MAJOR: u32 = 18;

/// Written beside the unpacked programs: the sha256 of the archive they came
/// from, so a re-run with the same archive leaves a running Postgres alone.
const STAMP: &str = ".archive-sha256";

/// What decided a Postgres build: its pins and build number, written into
/// the tree by tools/build-postgres.sh.
const BUILD_FILE: &str = "share/virtues-postgres-build";

/// Whether the tree at `new` is the same build as the one at `old`. Each
/// release builds the archive again, so its bytes and hash differ when
/// nothing that decides the build has. An archive from before the file
/// existed has none and is never the same.
fn same_build(new: &Path, old: &Path) -> bool {
    match (fs::read_to_string(new.join(BUILD_FILE)), fs::read_to_string(old.join(BUILD_FILE))) {
        (Ok(a), Ok(b)) => !a.trim().is_empty() && a == b,
        _ => false,
    }
}

/// The programs the installer and the services run, which the archive must
/// carry.
const TOOLS: [&str; 5] = ["postgres", "initdb", "pg_ctl", "pg_isready", "psql"];

/// The release asset that carries the bundled Postgres.
pub(crate) fn archive_name(arch: &str, os: &str) -> String {
    format!("virtues-postgres-{MAJOR}-{arch}-{os}.tar.gz")
}

pub(crate) fn programs_dir(cfg: &InstallConfig) -> PathBuf {
    cfg.share_virtues_dir().join(format!("postgres/{MAJOR}"))
}

pub(crate) fn bin_dir(cfg: &InstallConfig) -> PathBuf {
    programs_dir(cfg).join("bin")
}

/// A program from the bundled Postgres (`postgres`, `pg_isready`).
pub(crate) fn tool(cfg: &InstallConfig, name: &str) -> PathBuf {
    bin_dir(cfg).join(name)
}

/// The cluster.
pub(crate) fn cluster_dir(cfg: &InstallConfig) -> PathBuf {
    cfg.postgres_root.join("data")
}

/// The socket folder.
pub(crate) fn socket_dir(cfg: &InstallConfig) -> PathBuf {
    cfg.postgres_root.join("run")
}

/// Where launchd writes Postgres's output on a Mac. Linux has the journal.
pub(crate) fn log_dir(cfg: &InstallConfig) -> PathBuf {
    cfg.postgres_root.join("logs")
}

/// Where to look when Postgres doesn't start, as the end of a sentence.
pub(crate) fn log_hint(cfg: &InstallConfig) -> String {
    match cfg.platform {
        "macos" => format!("its log is {}", log_dir(cfg).join("postgres.log").display()),
        _ => "see journalctl -u virtues-postgres".to_string(),
    }
}

/// The folders of the Postgres root and their modes, all the Postgres
/// account's. Anyone may pass through the root and `run` to the socket, and
/// nobody but Postgres may list them or reach the cluster.
pub(crate) fn dirs(cfg: &InstallConfig) -> Vec<(PathBuf, u32)> {
    let mut dirs = vec![(cfg.postgres_root.clone(), 0o711), (cluster_dir(cfg), 0o700), (socket_dir(cfg), 0o711)];
    if cfg.platform == "macos" {
        dirs.push((log_dir(cfg), 0o700));
    }
    dirs
}

fn postgres_owner(cfg: &InstallConfig) -> Result<Owner> {
    owner(cfg.postgres_user, cfg.postgres_user)
}

/// What the install manifest records about the bundled Postgres, which core
/// reads to find it (`PostgresManifest`) and uninstall reads to remove it:
/// the account, which is also the superuser role, the root (the person's
/// database, so uninstall asks before removing it) and the service that runs
/// it. A manifest without it means the distro's Postgres.
pub(crate) fn manifest_entry(cfg: &InstallConfig, unit: &str) -> serde_json::Value {
    serde_json::json!({
        "bundled": true,
        "bin_dir": bin_dir(cfg),
        "data_dir": cluster_dir(cfg),
        "socket_dir": socket_dir(cfg),
        "os_user": cfg.postgres_user,
        "root": cfg.postgres_root,
        "unit": unit,
    })
}

/// Unpack the bundled Postgres from the release for `version`. Returns
/// whether it put a different build in place, which a running Postgres must
/// restart onto. The archive is unpacked beside the programs folder and
/// swapped in with renames, so a running Postgres keeps the files it has
/// open until it restarts.
pub(crate) async fn install_programs(cfg: &InstallConfig, version: &str, arch: &str, os: &str) -> Result<bool> {
    let name = archive_name(arch, os);
    let bytes = download::fetch_release_asset(cfg, version, &name).await?;
    let sha = download::sha256_hex(&bytes);
    let dest = programs_dir(cfg);
    if fs::read_to_string(dest.join(STAMP)).is_ok_and(|s| s.trim() == sha) {
        ui::skip(&format!("Postgres {MAJOR} with pgvector already installed ({})", dest.display()));
        return Ok(false);
    }

    let parent = dest.parent().expect("the Postgres folder has a parent");
    fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    let staging = parent.join(format!(".{MAJOR}.new"));
    let old = parent.join(format!(".{MAJOR}.old"));
    remove_if_present(&staging)?;
    remove_if_present(&old)?;
    fs::create_dir_all(&staging).with_context(|| format!("creating {}", staging.display()))?;
    let tmp = tempfile::tempdir().context("creating tempdir")?;
    let archive = tmp.path().join(&name);
    fs::write(&archive, &bytes).context("writing the Postgres archive to a tempdir")?;
    run_step(&format!("Unpack Postgres {MAJOR} with pgvector"), command(&untar_argv(&archive, &staging))).await?;

    if let Some(missing) = missing_files(&staging) {
        let _ = fs::remove_dir_all(&staging);
        bail!(
            "{name} has no {missing}, so it isn't a Postgres build this installer can use. \
             Nothing under {} was changed. Run the installer again, and if it stops here \
             again, the release is faulty.",
            dest.display()
        );
    }
    // The build already in place, from another release's archive. Swapping
    // it in would restart Postgres for nothing.
    if same_build(&staging, &dest) {
        let _ = fs::remove_dir_all(&staging);
        fs::write(dest.join(STAMP), format!("{sha}\n")).context("writing the Postgres stamp")?;
        ui::skip(&format!("Postgres {MAJOR} with pgvector already installed ({})", dest.display()));
        return Ok(false);
    }
    // tar run as root keeps the archive's owners, and the build machine's
    // users mean nothing here. Root owns what the services run.
    let staged = staging.display().to_string();
    run_quiet(&["chown", "-R", "0:0", &staged], "Own the Postgres files as root").await?;
    run_quiet(&["chmod", "-R", "go-w", &staged], "Make the Postgres files read-only for others").await?;
    fs::write(staging.join(STAMP), format!("{sha}\n")).context("writing the Postgres stamp")?;

    if dest.exists() {
        fs::rename(&dest, &old).with_context(|| format!("moving {} aside", dest.display()))?;
    }
    fs::rename(&staging, &dest).with_context(|| format!("moving Postgres into {}", dest.display()))?;
    remove_if_present(&old)?;
    ui::ok(&format!("Postgres {MAJOR} with pgvector → {}", dest.display()));
    Ok(true)
}

/// The Postgres root's folders, made and given their owner and modes. Only
/// the folders: the cluster's files are the Postgres account's from initdb.
/// The Postgres account owns the root, so none of them is followed if it is
/// a link.
pub(crate) async fn prepare_dirs(cfg: &InstallConfig) -> Result<()> {
    if let Some(parent) = cfg.postgres_root.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let owner = postgres_owner(cfg)?;
    for (dir, mode) in dirs(cfg) {
        ensure_dir(&dir, mode, owner)?;
    }
    ui::ok(&format!("Postgres folders ready ({})", cfg.postgres_root.display()));
    Ok(())
}

/// Make the cluster unless it is there. A cluster of another major, or a
/// folder of something else, stops the install with nothing in it changed.
pub(crate) async fn init_cluster(cfg: &InstallConfig) -> Result<()> {
    let cluster = cluster_dir(cfg);
    refuse_link(&cluster)?;
    match read_private(&cluster.join("PG_VERSION"))?.ok_or(()) {
        Ok(v) if v.trim() == MAJOR.to_string() => {
            ui::skip(&format!("Postgres cluster already at {}", cluster.display()));
            Ok(())
        }
        Ok(v) => bail!(
            "The Postgres cluster at {} is version {}, and this release runs Postgres {MAJOR}. \
             Nothing in it was changed. Upgrading a cluster between versions isn't built yet.",
            cluster.display(),
            v.trim()
        ),
        Err(_) => {
            if fs::read_dir(&cluster).is_ok_and(|mut d| d.next().is_some()) {
                bail!(
                    "{} has files in it but isn't a Postgres cluster, so the installer won't \
                     create a database over them. Move that folder aside, then run the installer again.",
                    cluster.display()
                );
            }
            run_step("Create the Postgres cluster", as_user(cfg.postgres_user, &cfg.postgres_root, &initdb_argv(cfg)))
                .await
        }
    }
}

/// Write `pg_hba.conf` and `pg_ident.conf`, every run, so the cluster's
/// access rules are always these. Returns whether either changed.
pub(crate) async fn write_access_rules(cfg: &InstallConfig) -> Result<bool> {
    let owner = postgres_owner(cfg)?;
    let mut changed = false;
    for (file, body) in [("pg_hba.conf", pg_hba(cfg.postgres_user)), ("pg_ident.conf", pg_ident(cfg.service_user))] {
        changed |= write_private(&cluster_dir(cfg).join(file), &body, 0o600, Some(owner))?;
    }
    Ok(changed)
}

/// Wait for Postgres on its socket. Crash recovery after a power cut can
/// take a while on a large index, so the wait is generous.
pub(crate) async fn wait_ready(cfg: &InstallConfig) -> Result<()> {
    for _ in 0..120 {
        if succeeds(command(&pg_isready_argv(cfg))).await {
            ui::ok(&format!("Postgres is accepting connections in {}", socket_dir(cfg).display()));
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    bail!(
        "Postgres didn't start within two minutes, so {}. Fix what it says, then run the installer again.",
        log_hint(cfg)
    )
}

/// The roles, database, extension and settings the Linux install has always
/// made on the distro's Postgres (`install::provision_db` says why each is
/// there), made as the superuser.
pub(crate) async fn provision(cfg: &InstallConfig) -> Result<()> {
    if !says_yes(cfg, "postgres", "SELECT 1 FROM pg_roles WHERE rolname='virtues'").await? {
        run_step(
            "Create Postgres role 'virtues'",
            superuser(cfg, "postgres", "CREATE ROLE virtues LOGIN NOSUPERUSER NOCREATEROLE CREATEDB"),
        )
        .await?;
    } else {
        ui::skip("Postgres role 'virtues' already exists");
    }
    for (role, former) in install::SEPARATION_ROLES.into_iter().zip(install::FORMER_SEPARATION_ROLES) {
        let exists = |name: &str| {
            let sql = format!("SELECT 1 FROM pg_roles WHERE rolname='{name}'");
            async move { says_yes(cfg, "postgres", &sql).await }
        };
        if !exists(role).await? && exists(former).await? {
            run_step(
                &format!("Rename Postgres role '{former}' to '{role}'"),
                superuser(cfg, "postgres", &format!("ALTER ROLE {former} RENAME TO {role}")),
            )
            .await?;
        } else if !exists(role).await? {
            run_step(
                &format!("Create Postgres role '{role}'"),
                superuser(cfg, "postgres", &format!("CREATE ROLE {role} NOLOGIN")),
            )
            .await?;
        } else {
            ui::skip(&format!("Postgres role '{role}' already exists"));
        }
        run_step(
            &format!("Grant '{role}' to 'virtues'"),
            superuser(cfg, "postgres", &format!("GRANT {role} TO virtues WITH ADMIN OPTION")),
        )
        .await?;
    }
    if !says_yes(cfg, "postgres", "SELECT 1 FROM pg_database WHERE datname='virtues'").await? {
        run_step(
            "Create Postgres database 'virtues'",
            superuser(cfg, "postgres", "CREATE DATABASE virtues OWNER virtues"),
        )
        .await?;
    } else {
        ui::skip("Postgres database 'virtues' already exists");
    }
    run_step("Install pgvector extension", superuser(cfg, "virtues", "CREATE EXTENSION IF NOT EXISTS vector")).await?;

    for (k, v) in install::DURABILITY_SETTINGS {
        let set = superuser(cfg, "postgres", &format!("ALTER SYSTEM SET {k} = '{v}'"));
        if run_step(&format!("Postgres: set {k}={v}"), set).await.is_err() {
            ui::warn(&format!("Postgres: could not set {k} — skipping"));
        }
    }
    run_step("Postgres: reload config", superuser(cfg, "postgres", "SELECT pg_reload_conf()")).await
}

/// `sql` run as the superuser: [`psql_argv`] as the Postgres account.
pub(crate) fn superuser(cfg: &InstallConfig, database: &str, sql: &str) -> Command {
    as_user(cfg.postgres_user, &cfg.postgres_root, &psql_argv(cfg, database, sql))
}

/// Whether a superuser query printed `1`. A query that fails is an error,
/// not a no: a missing role and an unreachable Postgres must not look alike.
async fn says_yes(cfg: &InstallConfig, database: &str, sql: &str) -> Result<bool> {
    let out = superuser(cfg, database, sql).stdin(std::process::Stdio::null()).output().await?;
    if !out.status.success() {
        bail!(
            "Postgres refused `{sql}`: {}. To find out why, {}.",
            String::from_utf8_lossy(&out.stderr).trim(),
            log_hint(cfg)
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim() == "1")
}

/// Who reaches the bundled cluster, and how. Every rule is `local`, since
/// Postgres listens only on its socket. The superuser role has the Postgres
/// account's name, and only that account reaches it. The two restricted
/// logins take the password the server derives for them (core's
/// `database::restricted`), written the way core's `db-logins` repair writes
/// the writer's line. So do the logins the server makes for each skill's
/// view, named like the skill's schema (`skill_<slug>`), which the last
/// line matches as a pattern (Postgres 16 and later).
pub(crate) fn pg_hba(postgres_user: &str) -> String {
    format!(
        "# Written by virtues-installer, which replaces this file on every install.\n\
         # Postgres listens only on its socket. pg_ident.conf says which OS user\n\
         # logs in as the role virtues.\n\
         local all     {postgres_user} peer\n\
         local all     virtues peer map=virtues\n\
         local virtues virtues_skill_writer scram-sha-256\n\
         local virtues virtues_view_reader scram-sha-256\n\
         local virtues /^skill_ scram-sha-256\n"
    )
}

/// The server's account is the role `virtues`.
pub(crate) fn pg_ident(service_user: &str) -> String {
    format!(
        "# Written by virtues-installer, which replaces this file on every install.\n\
         virtues {service_user} virtues\n"
    )
}

/// initdb as the Postgres account. Text sorts with the builtin `C.UTF-8`
/// collation, the same on every machine, so a move between machines sorts
/// the same. `--locale=C` keeps initdb from depending on the system's own
/// locales. With no `-U`, the superuser role takes the account's name, which
/// is the role core's admin commands log in as.
pub(crate) fn initdb_argv(cfg: &InstallConfig) -> Vec<String> {
    strings(&[
        &tool(cfg, "initdb").display().to_string(),
        "-D",
        &cluster_dir(cfg).display().to_string(),
        "--encoding=UTF8",
        "--locale=C",
        "--locale-provider=builtin",
        "--builtin-locale=C.UTF-8",
        "--data-checksums",
        "--auth-local=peer",
        "--auth-host=scram-sha-256",
    ])
}

/// The `postgres` command line both service managers run: its socket in
/// `run`, and no TCP listener at all.
pub(crate) fn server_argv(cfg: &InstallConfig) -> Vec<String> {
    strings(&[
        &tool(cfg, "postgres").display().to_string(),
        "-D",
        &cluster_dir(cfg).display().to_string(),
        "-k",
        &socket_dir(cfg).display().to_string(),
        "-c",
        "listen_addresses=",
    ])
}

/// `sql` on the socket, as whichever role the account running it maps to.
/// [`superuser`] runs it as the Postgres account.
pub(crate) fn psql_argv(cfg: &InstallConfig, database: &str, sql: &str) -> Vec<String> {
    strings(&[
        &tool(cfg, "psql").display().to_string(),
        "-X",
        "-v",
        "ON_ERROR_STOP=1",
        "-h",
        &socket_dir(cfg).display().to_string(),
        "-d",
        database,
        "-tAc",
        sql,
    ])
}

pub(crate) fn pg_isready_argv(cfg: &InstallConfig) -> Vec<String> {
    strings(&[
        &tool(cfg, "pg_isready").display().to_string(),
        "-h",
        &socket_dir(cfg).display().to_string(),
        "-t",
        "1",
    ])
}

/// `SELECT 1` as the role `virtues`, for the post-install check, run as the
/// server's account. The distro's psql finds its own socket.
pub(crate) fn server_check_argv(cfg: &InstallConfig) -> Vec<String> {
    match cfg.postgres {
        PostgresSource::Distro => strings(&["psql", "-d", "virtues", "-c", "SELECT 1"]),
        PostgresSource::Bundled => strings(&[
            &tool(cfg, "psql").display().to_string(),
            "-X",
            "-h",
            &socket_dir(cfg).display().to_string(),
            "-U",
            "virtues",
            "-d",
            "virtues",
            "-c",
            "SELECT 1",
        ]),
    }
}

fn untar_argv(archive: &Path, into: &Path) -> Vec<String> {
    strings(&["tar", "-xzf", &archive.display().to_string(), "-C", &into.display().to_string()])
}

/// The first file an unpacked Postgres needs and lacks: the programs the
/// installer and the services run, and pgvector. A build configured with a
/// prefix that doesn't name Postgres keeps its extensions under
/// `share/postgresql/extension`, and one that does under `share/extension`.
fn missing_files(root: &Path) -> Option<String> {
    for tool in TOOLS {
        if !root.join("bin").join(tool).is_file() {
            return Some(format!("bin/{tool}"));
        }
    }
    let vector = ["share/extension/vector.control", "share/postgresql/extension/vector.control"];
    if !vector.iter().any(|p| root.join(p).is_file()) {
        return Some("pgvector (share/extension/vector.control)".to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{linux::Linux, macos::MacOs, Platform};

    #[test]
    fn the_same_build_from_another_release_is_left_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let (new, old) = (tmp.path().join("new"), tmp.path().join("old"));
        for d in [&new, &old] {
            fs::create_dir_all(d.join("share")).unwrap();
        }
        assert!(!same_build(&new, &old), "an archive from before the file existed is never the same");
        fs::write(new.join(BUILD_FILE), "postgres=18.7\npgvector=0.8.7\nlz4=1.10.0\nbuild=1\n").unwrap();
        assert!(!same_build(&new, &old));
        fs::write(old.join(BUILD_FILE), "postgres=18.7\npgvector=0.8.7\nlz4=1.10.0\nbuild=1\n").unwrap();
        assert!(same_build(&new, &old));
        fs::write(old.join(BUILD_FILE), "postgres=18.6\npgvector=0.8.7\nlz4=1.10.0\nbuild=1\n").unwrap();
        assert!(!same_build(&new, &old));
        fs::write(new.join(BUILD_FILE), "").unwrap();
        fs::write(old.join(BUILD_FILE), "").unwrap();
        assert!(!same_build(&new, &old), "an empty file says nothing");
    }

    fn linux() -> InstallConfig {
        InstallConfig::at(&Linux::LAYOUT, "/usr/local".into(), "/var/lib/virtues".into())
    }

    fn mac() -> InstallConfig {
        InstallConfig::at(&MacOs::LAYOUT, "/usr/local".into(), "/usr/local/var/virtues".into())
    }

    #[test]
    fn each_platform_keeps_postgres_in_its_own_root() {
        let l = linux();
        assert_eq!(archive_name("x86_64", "linux"), "virtues-postgres-18-x86_64-linux.tar.gz");
        assert_eq!(archive_name("aarch64", "darwin"), "virtues-postgres-18-aarch64-darwin.tar.gz");
        assert_eq!(tool(&l, "postgres"), Path::new("/usr/local/share/virtues/postgres/18/bin/postgres"));
        assert_eq!(cluster_dir(&l), Path::new("/var/lib/virtues-postgres/data"));
        assert_eq!(socket_dir(&l), Path::new("/var/lib/virtues-postgres/run"));
        assert_eq!(l.postgres_user, "virtues-postgres");
        let m = mac();
        assert_eq!(cluster_dir(&m), Path::new("/usr/local/var/virtues-postgres/data"));
        assert_eq!(socket_dir(&m), Path::new("/usr/local/var/virtues-postgres/run"));
        assert_eq!(m.postgres_user, "_virtuespg");
        assert!(!cluster_dir(&m).starts_with(&m.data_dir), "outside the server's state root");
        assert_eq!(log_hint(&m), "its log is /usr/local/var/virtues-postgres/logs/postgres.log");
        assert_eq!(log_hint(&l), "see journalctl -u virtues-postgres");
    }

    /// Anyone may pass through the root and `run` to the socket, nobody
    /// else may list them, and the cluster is the Postgres account's alone.
    #[test]
    fn any_account_reaches_the_socket_and_only_postgres_the_cluster() {
        let dirs = dirs(&linux());
        assert_eq!(
            dirs,
            [
                (PathBuf::from("/var/lib/virtues-postgres"), 0o711),
                (PathBuf::from("/var/lib/virtues-postgres/data"), 0o700),
                (PathBuf::from("/var/lib/virtues-postgres/run"), 0o711),
            ]
        );
        let mac = super::dirs(&mac());
        assert!(mac.contains(&(PathBuf::from("/usr/local/var/virtues-postgres/run"), 0o711)));
        assert!(mac.contains(&(PathBuf::from("/usr/local/var/virtues-postgres/logs"), 0o700)));
        assert!(mac.iter().all(|(_, mode)| mode & 0o066 == 0), "no other account reads or writes");
    }

    #[test]
    fn the_manifest_says_where_the_bundled_postgres_is() {
        assert_eq!(
            manifest_entry(&linux(), "virtues-postgres"),
            serde_json::json!({
                "bundled": true,
                "bin_dir": "/usr/local/share/virtues/postgres/18/bin",
                "data_dir": "/var/lib/virtues-postgres/data",
                "socket_dir": "/var/lib/virtues-postgres/run",
                "os_user": "virtues-postgres",
                "root": "/var/lib/virtues-postgres",
                "unit": "virtues-postgres",
            })
        );
        assert_eq!(manifest_entry(&mac(), "com.virtues.postgres")["os_user"], "_virtuespg");
    }

    #[test]
    fn postgres_runs_from_the_bundle_on_its_socket() {
        let cfg = linux();
        assert_eq!(
            initdb_argv(&cfg),
            [
                "/usr/local/share/virtues/postgres/18/bin/initdb",
                "-D",
                "/var/lib/virtues-postgres/data",
                "--encoding=UTF8",
                "--locale=C",
                "--locale-provider=builtin",
                "--builtin-locale=C.UTF-8",
                "--data-checksums",
                "--auth-local=peer",
                "--auth-host=scram-sha-256",
            ]
        );
        assert_eq!(
            server_argv(&cfg),
            [
                "/usr/local/share/virtues/postgres/18/bin/postgres",
                "-D",
                "/var/lib/virtues-postgres/data",
                "-k",
                "/var/lib/virtues-postgres/run",
                "-c",
                "listen_addresses=",
            ]
        );
        assert_eq!(
            psql_argv(&cfg, "virtues", "SELECT 1"),
            [
                "/usr/local/share/virtues/postgres/18/bin/psql",
                "-X",
                "-v",
                "ON_ERROR_STOP=1",
                "-h",
                "/var/lib/virtues-postgres/run",
                "-d",
                "virtues",
                "-tAc",
                "SELECT 1",
            ]
        );
        let admin = superuser(&cfg, "virtues", "SELECT 1");
        let admin: Vec<String> = std::iter::once(admin.as_std().get_program())
            .chain(admin.as_std().get_args())
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(admin[..4], ["sudo", "-u", "virtues-postgres", "/usr/local/share/virtues/postgres/18/bin/psql"]);
        assert_eq!(
            pg_isready_argv(&cfg),
            ["/usr/local/share/virtues/postgres/18/bin/pg_isready", "-h", "/var/lib/virtues-postgres/run", "-t", "1"]
        );
        assert_eq!(server_check_argv(&cfg)[..5], ["/usr/local/share/virtues/postgres/18/bin/psql", "-X", "-h", "/var/lib/virtues-postgres/run", "-U"]);
        let mut distro = linux();
        distro.postgres = PostgresSource::Distro;
        assert_eq!(server_check_argv(&distro), ["psql", "-d", "virtues", "-c", "SELECT 1"], "the check a distro box always ran");
    }

    /// Only the Postgres account is the superuser, the server's account is
    /// the role `virtues`, and nothing listens on TCP.
    #[test]
    fn only_the_postgres_account_is_the_superuser() {
        let hba = pg_hba("virtues-postgres");
        let rules: Vec<Vec<&str>> = hba
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| l.split_whitespace().collect())
            .collect();
        assert!(rules.iter().all(|r| r[0] == "local"), "no host rules: {rules:?}");
        assert!(rules.contains(&vec!["local", "all", "virtues-postgres", "peer"]));
        assert!(rules.contains(&vec!["local", "all", "virtues", "peer", "map=virtues"]));
        assert_eq!(rules.len(), 5);
        // The lines core's `db-logins` repair looks for.
        for role in ["virtues_skill_writer", "virtues_view_reader", "/^skill_"] {
            assert!(rules.contains(&vec!["local", "virtues", role, "scram-sha-256"]), "{role}");
        }
        assert!(!hba.contains("trust"));

        let ident: Vec<Vec<String>> = pg_ident("_virtues")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split_whitespace().map(String::from).collect())
            .collect();
        assert_eq!(ident, [["virtues", "_virtues", "virtues"]]);
    }

    #[test]
    fn an_unpacked_postgres_must_carry_its_tools_and_pgvector() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert_eq!(missing_files(root).as_deref(), Some("bin/postgres"));
        fs::create_dir_all(root.join("bin")).unwrap();
        for tool in TOOLS {
            fs::write(root.join("bin").join(tool), "").unwrap();
        }
        assert!(missing_files(root).unwrap().starts_with("pgvector"));
        fs::create_dir_all(root.join("share/extension")).unwrap();
        fs::write(root.join("share/extension/vector.control"), "").unwrap();
        assert_eq!(missing_files(root), None);
        assert_eq!(
            untar_argv(Path::new("/tmp/a.tar.gz"), Path::new("/x/.18.new")),
            ["tar", "-xzf", "/tmp/a.tar.gz", "-C", "/x/.18.new"]
        );
    }
}
