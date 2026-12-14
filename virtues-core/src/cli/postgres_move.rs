//! `sudo virtues postgres move-to-bundled`: move a Linux box from the
//! distro's Postgres 18 onto the Postgres the release bundles, which every
//! new install runs (`database::cluster`).
//!
//! The steps, each of which stops with a sentence and leaves the box on the
//! distro's Postgres when it can't go on:
//!
//! 1. Check the box runs the distro's Postgres 18 (a manifest with no
//!    `postgres` object), that no bundled cluster is there yet, and that the
//!    bundled programs are installed, fetching
//!    `virtues-postgres-18-<arch>-linux.tar.gz` from this release when not.
//! 2. Check free space for the dump and the new cluster, then stop the server
//!    and dump the database from the distro's cluster.
//! 3. Make the bundled cluster the way the installer does: the
//!    `virtues-postgres` account, its folders and modes, `initdb`, the access
//!    rules and its unit (`tools/virtues-installer/src/platform/postgres.rs`,
//!    kept in step by a test here).
//! 4. Make the roles the old cluster had, restore into the new one, update
//!    pgvector, set the restricted logins, and compare every table's row count
//!    with the old cluster's.
//! 5. Switch: `DATABASE_URL`, the manifest's `postgres` object and the
//!    server's unit, then stop and turn off the distro's Postgres and start the
//!    server.
//!
//! The distro's cluster and packages stay, stopped, so `--undo` can switch
//! back while they are there. What the server wrote after the move stays in
//! the bundled cluster and does not go back with an undo.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::ui;
use crate::database::cluster::Cluster;

/// The Postgres major the release bundles, and the only one this moves from.
const MAJOR: u32 = 18;
/// The bundled Postgres's account, root and unit on Linux, as the installer
/// makes them (`Linux::LAYOUT`, `BUNDLED_POSTGRES_UNIT`).
const PG_USER: &str = "virtues-postgres";
const PG_ROOT: &str = "/var/lib/virtues-postgres";
const PG_UNIT: &str = "virtues-postgres";
const PG_UNIT_PATH: &str = "/etc/systemd/system/virtues-postgres.service";
const SERVER_UNIT_PATH: &str = "/etc/systemd/system/virtues.service";
/// The distro's Postgres unit and default cluster.
const DISTRO_UNIT: &str = "postgresql";
const DISTRO_CLUSTER: &str = "/var/lib/postgresql/18/main";
/// What `--undo` needs to put back, beside the release, where only root
/// writes.
const MOVE_RECORD: &str = "/usr/local/share/virtues/postgres-move.json";
/// The programs this move and the services run, which the bundle must carry.
const TOOLS: [&str; 7] = ["postgres", "initdb", "pg_ctl", "pg_isready", "psql", "pg_dump", "pg_restore"];

/// Where the bundled Postgres is on this box.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Bundled {
    /// `<prefix>/share/virtues/postgres/18`.
    programs: PathBuf,
    root: PathBuf,
}

impl Bundled {
    fn linux(prefix: &Path) -> Self {
        Bundled { programs: prefix.join(format!("share/virtues/postgres/{MAJOR}")), root: PathBuf::from(PG_ROOT) }
    }
    fn bin(&self) -> PathBuf {
        self.programs.join("bin")
    }
    fn tool(&self, name: &str) -> String {
        self.bin().join(name).display().to_string()
    }
    fn data(&self) -> PathBuf {
        self.root.join("data")
    }
    fn run(&self) -> PathBuf {
        self.root.join("run")
    }
    /// As `database::cluster` reads it once the manifest says so.
    fn cluster(&self) -> Cluster {
        Cluster {
            bundled: true,
            bin_dir: Some(self.bin()),
            root: Some(self.root.clone()),
            data_dir: Some(self.data()),
            socket_dir: self.run(),
            os_user: PG_USER.to_string(),
            unit: PG_UNIT.to_string(),
        }
    }
}

// ── What the installer writes, the same here ───────────────────────────────

/// `pg_hba.conf`, as `platform::postgres::pg_hba` writes it, with each
/// restricted role under both its names (see there).
fn pg_hba() -> String {
    format!(
        "# Written by virtues-installer, which replaces this file on every install.\n\
         # Postgres listens only on its socket. pg_ident.conf says which OS user\n\
         # logs in as the role virtues.\n\
         local all     {PG_USER} peer\n\
         local all     virtues peer map=virtues\n\
         local virtues virtues_skill_writer scram-sha-256\n\
         local virtues virtues_view_reader scram-sha-256\n\
         local virtues virtues_skill_writer scram-sha-256\n\
         local virtues virtues_view_reader scram-sha-256\n\
         local virtues /^skill_ scram-sha-256\n"
    )
}

/// `pg_ident.conf`, as `platform::postgres::pg_ident` writes it.
fn pg_ident(service_user: &str) -> String {
    format!(
        "# Written by virtues-installer, which replaces this file on every install.\n\
         virtues {service_user} virtues\n"
    )
}

/// The root and `run` let any account reach the socket by name; the cluster
/// is the account's alone (`platform::postgres::dirs`).
fn dirs(b: &Bundled) -> [(PathBuf, u32); 3] {
    [(b.root.clone(), 0o711), (b.data(), 0o700), (b.run(), 0o711)]
}

fn useradd_argv(b: &Bundled) -> Vec<String> {
    let root = b.root.display().to_string();
    ["useradd", "--system", "--user-group", "--no-create-home", "--home-dir", &root, "--shell", "/usr/sbin/nologin", PG_USER]
        .map(String::from)
        .to_vec()
}

fn initdb_argv(b: &Bundled) -> Vec<String> {
    let data = b.data().display().to_string();
    [
        b.tool("initdb").as_str(),
        "-D",
        &data,
        "--encoding=UTF8",
        "--locale=C",
        "--locale-provider=builtin",
        "--builtin-locale=C.UTF-8",
        "--data-checksums",
        "--auth-local=peer",
        "--auth-host=scram-sha-256",
    ]
    .map(String::from)
    .to_vec()
}

fn server_argv(b: &Bundled) -> Vec<String> {
    let (data, run) = (b.data().display().to_string(), b.run().display().to_string());
    [b.tool("postgres").as_str(), "-D", &data, "-k", &run, "-c", "listen_addresses="].map(String::from).to_vec()
}

/// The installer's `POSTGRES_UNIT_TEMPLATE`, character for character.
const POSTGRES_UNIT_TEMPLATE: &str = r#"[Unit]
Description=Postgres for Virtues
Documentation=https://virtues.com/docs
Before=virtues.service
# As in virtues.service: never start on an empty folder of the boot disk
# when the data disk isn't mounted.
RequiresMountsFor=__ROOT__

[Service]
Type=simple
User=__USER__
Group=__USER__
ExecStart=__EXEC__
ExecReload=/bin/kill -HUP $MAINPID
# SIGINT is Postgres's fast shutdown, which ends sessions instead of waiting
# for the server to close them. KillMode=mixed sends it to the postmaster
# alone, which then stops its own processes.
KillMode=mixed
KillSignal=SIGINT
# WAL replay after an unclean shutdown can take minutes on a large index, so
# a start is never cut short.
TimeoutStartSec=infinity
TimeoutStopSec=120
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
"#;

fn postgres_unit(b: &Bundled) -> String {
    POSTGRES_UNIT_TEMPLATE
        .replace("__USER__", PG_USER)
        .replace("__ROOT__", &b.root.display().to_string())
        .replace("__EXEC__", &server_argv(b).join(" "))
}

/// The manifest's `postgres` object, as `platform::postgres::manifest_entry`.
fn manifest_entry(b: &Bundled) -> serde_json::Value {
    serde_json::json!({
        "bundled": true,
        "bin_dir": b.bin(),
        "data_dir": b.data(),
        "socket_dir": b.run(),
        "os_user": PG_USER,
        "root": b.root,
        "unit": PG_UNIT,
    })
}

/// `DATABASE_URL` for the bundled cluster: the socket folder as the host.
fn database_url(b: &Bundled) -> String {
    format!("postgres://virtues@{}/virtues", b.run().display().to_string().replace('/', "%2F"))
}

/// The roles the installer makes beside `virtues`, and the settings it
/// gives every cluster (`install::SEPARATION_ROLES`, `DURABILITY_SETTINGS`).
const DURABILITY_SETTINGS: [(&str, &str); 5] = [
    ("wal_compression", "lz4"),
    ("checkpoint_timeout", "15min"),
    ("checkpoint_completion_target", "0.9"),
    ("max_wal_size", "4GB"),
    ("min_wal_size", "1GB"),
];

/// The server's unit, waiting for the bundled Postgres instead of the
/// distro's: the lines the installer's `server_unit` writes for each. `None`
/// when the unit has no `pg_isready` wait to change, which is not a unit this
/// command knows.
fn retarget_server_unit(unit: &str, b: &Bundled) -> Option<String> {
    let wait = format!(
        "ExecStartPre=/bin/sh -c 'until {} -h {} -d virtues -U virtues -t 1 >/dev/null 2>&1; do sleep 1; done'",
        b.tool("pg_isready"),
        b.run().display()
    );
    let mut found = false;
    let lines: Vec<String> = unit
        .lines()
        .map(|line| {
            if line.starts_with("ExecStartPre=") && line.contains("pg_isready") {
                found = true;
                wait.clone()
            } else if line.starts_with("After=") || line.starts_with("Wants=") || line.starts_with("Requires=") {
                line.replace("postgresql.service", &format!("{PG_UNIT}.service"))
            } else {
                line.to_string()
            }
        })
        .collect();
    found.then(|| lines.join("\n") + "\n")
}

// ── The checks, as plain decisions ─────────────────────────────────────────

/// Why the box can't move, or `None` when it can. `manifest_bundled`: the
/// manifest has a bundled `postgres` object. `distro_version`: the distro
/// server's `server_version_num`. `cluster_has_files`: the bundled cluster
/// folder exists with something in it.
fn refusal(manifest_bundled: bool, distro_version: Option<&str>, cluster_has_files: bool) -> Option<String> {
    if manifest_bundled {
        return Some("This server already runs the bundled Postgres, so there is nothing to move.".into());
    }
    match distro_version.map(str::trim) {
        None => {
            return Some(
                "The distro's Postgres didn't answer, so its database can't be copied. Start it \
                 (sudo systemctl start postgresql), then run this again."
                    .into(),
            )
        }
        Some(v) if !v.starts_with(&MAJOR.to_string()) || v.len() != 6 => {
            return Some(format!(
                "The distro's Postgres is version {v}, and this moves only from Postgres {MAJOR}. Nothing was changed."
            ))
        }
        Some(_) => {}
    }
    if cluster_has_files {
        return Some(format!(
            "{PG_ROOT}/data already has files in it, so this won't make a cluster over them. Nothing was \
             changed. Move that folder aside, then run this again."
        ));
    }
    None
}

/// Free space each place needs, from the database's size: the dump, and the
/// new cluster with room for its indexes to be built.
fn space_needed(database_bytes: u64) -> (u64, u64) {
    const GIB: u64 = 1024 * 1024 * 1024;
    (database_bytes + GIB, database_bytes * 2 + GIB)
}

/// Every table in the database with its row count, as `name|count` lines.
/// One statement, so the old and the new cluster answer the same question.
const ROW_COUNTS_SQL: &str = "SELECT format('%I.%I', table_schema, table_name) || '|' || \
     (xpath('/row/c/text()', query_to_xml(format('SELECT count(*) AS c FROM %I.%I', table_schema, table_name), false, true, '')))[1]::text \
     FROM information_schema.tables \
     WHERE table_type = 'BASE TABLE' AND table_schema NOT IN ('pg_catalog', 'information_schema') \
     ORDER BY 1";

fn parse_counts(text: &str) -> BTreeMap<String, i64> {
    text.lines()
        .filter_map(|l| l.rsplit_once('|'))
        .filter_map(|(name, n)| Some((name.to_string(), n.trim().parse().ok()?)))
        .collect()
}

/// The tables whose counts differ, or are on one side only, as one sentence.
fn count_mismatch(old: &BTreeMap<String, i64>, new: &BTreeMap<String, i64>) -> Option<String> {
    let mut wrong: Vec<String> = Vec::new();
    for (table, n) in old {
        match new.get(table) {
            Some(m) if m == n => {}
            Some(m) => wrong.push(format!("{table} has {m} rows instead of {n}")),
            None => wrong.push(format!("{table} is missing")),
        }
    }
    for table in new.keys().filter(|t| !old.contains_key(*t)) {
        wrong.push(format!("{table} is new"));
    }
    (!wrong.is_empty()).then(|| wrong.join(", "))
}

/// The statements that make the old cluster's own roles again: every role
/// whose name starts with `virtues`, and each skill's own login (`skill_`,
/// `database::restricted::begin_skill`), without superuser, then the
/// memberships among them. The restore grants those logins their tables and
/// stops at the first grant to a role that is missing. The server's admin
/// option on a skill's login comes across too, so it can set that login's
/// password again. Passwords are not copied; the restricted logins are set
/// from the box key afterwards, a skill's own on its next write, and
/// `virtues` logs in by peer auth.
const ROLES_SQL: &str = "SELECT format('CREATE ROLE %I %s %s %s %s', rolname, \
       CASE WHEN rolcanlogin THEN 'LOGIN' ELSE 'NOLOGIN' END, \
       CASE WHEN rolcreatedb THEN 'CREATEDB' ELSE 'NOCREATEDB' END, \
       CASE WHEN rolcreaterole THEN 'CREATEROLE' ELSE 'NOCREATEROLE' END, \
       CASE WHEN rolinherit THEN 'INHERIT' ELSE 'NOINHERIT' END) \
     FROM pg_roles WHERE (rolname LIKE 'virtues%' OR rolname LIKE 'skill\\_%') AND NOT rolsuper AND rolname <> 'virtues-postgres' \
     UNION ALL \
     SELECT format('GRANT %I TO %I%s', r.rolname, m.rolname, CASE WHEN a.admin_option THEN ' WITH ADMIN OPTION' ELSE '' END) \
     FROM pg_auth_members a JOIN pg_roles r ON r.oid = a.roleid JOIN pg_roles m ON m.oid = a.member \
     WHERE (r.rolname LIKE 'virtues%' OR r.rolname LIKE 'skill\\_%') AND m.rolname LIKE 'virtues%' AND NOT m.rolsuper";

/// What `--undo` puts back.
#[derive(Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct MoveRecord {
    database_url_before: String,
    server_unit_before: String,
    moved_at: chrono::DateTime<chrono::Utc>,
}

// ── Running it ─────────────────────────────────────────────────────────────

fn refuse(why: impl Into<String>) -> crate::Error {
    crate::Error::Other(why.into())
}

/// Run `argv` (as root), with output captured. `Err` carries what it said.
fn run(argv: &[String]) -> Result<String, String> {
    let out = Command::new(&argv[0]).args(&argv[1..]).output().map_err(|e| format!("could not run {}: {e}", argv[0]))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// `sql` as `cluster`'s superuser in `database`, its rows as text.
fn sql(cluster: &Cluster, database: &str, sql: &str) -> Result<String, String> {
    let out = cluster
        .as_superuser("psql")
        .args(["-X", "-v", "ON_ERROR_STOP=1", "-tA", "-d", database, "-c", sql])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run psql as {}: {e}", cluster.os_user))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn wait_ready(b: &Bundled) -> bool {
    let argv = [b.tool("pg_isready"), "-h".into(), b.run().display().to_string(), "-t".into(), "1".into()];
    for _ in 0..120 {
        if run(&argv).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    false
}

fn bundle_missing(b: &Bundled) -> Option<String> {
    TOOLS.iter().find(|t| !b.bin().join(t).is_file()).map(|t| format!("bin/{t}")).or_else(|| {
        let vector = ["share/extension/vector.control", "share/postgresql/extension/vector.control"];
        (!vector.iter().any(|p| b.programs.join(p).is_file())).then(|| "pgvector".to_string())
    })
}

/// Fetch and unpack this release's Postgres when the box doesn't have it,
/// the way the installer's `install_programs` does: checked against its
/// sha256, unpacked beside the programs folder, owned by root, read-only to
/// others, then renamed into place.
async fn ensure_bundle(b: &Bundled) -> Result<(), crate::Error> {
    if bundle_missing(b).is_none() {
        return Ok(());
    }
    let tag = crate::codename::version();
    let name = format!("virtues-postgres-{MAJOR}-{}-linux.tar.gz", super::update::host_arch());
    let base = format!("https://github.com/{}/releases/download/{tag}", super::update::RELEASE_REPO);
    ui::step(&format!("downloading {name}…"));
    let work = super::update::mkstage()?;
    let work_path: &Path = work.as_ref();
    let file = super::update::download_verified(&format!("{base}/{name}"), &format!("{base}/{name}.sha256"), &work_path.join(&name))
        .await
        .map_err(|e| refuse(format!("Couldn't fetch {name} for {tag} ({e}). Nothing was changed.")))?;
    let parent = b.programs.parent().expect("the Postgres folder has a parent").to_path_buf();
    fs::create_dir_all(&parent).map_err(|e| refuse(format!("creating {}: {e}", parent.display())))?;
    let staging = parent.join(format!(".{MAJOR}.new"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| refuse(format!("creating {}: {e}", staging.display())))?;
    tar::Archive::new(flate2::read::GzDecoder::new(file))
        .unpack(&staging)
        .map_err(|e| refuse(format!("unpacking {name}: {e}. Nothing was changed.")))?;
    let unpacked = Bundled { programs: staging.clone(), root: b.root.clone() };
    if let Some(missing) = bundle_missing(&unpacked) {
        let _ = fs::remove_dir_all(&staging);
        return Err(refuse(format!("{name} has no {missing}, so it isn't a Postgres this can use. Nothing was changed.")));
    }
    let staged = staging.display().to_string();
    for argv in [["chown", "-R", "0:0", staged.as_str()], ["chmod", "-R", "go-w", staged.as_str()]] {
        run(&argv.map(String::from)).map_err(|e| refuse(format!("{}: {e}", argv[0])))?;
    }
    if b.programs.exists() {
        let _ = fs::remove_dir_all(&b.programs);
    }
    fs::rename(&staging, &b.programs).map_err(|e| refuse(format!("moving Postgres into {}: {e}", b.programs.display())))?;
    ui::ok(&format!("Postgres {MAJOR} with pgvector → {}", b.programs.display()));
    Ok(())
}

/// Make the account, folders, cluster, access rules and unit, then start it.
fn make_cluster(b: &Bundled) -> Result<(), String> {
    if !Command::new("id").arg(PG_USER).output().is_ok_and(|o| o.status.success()) {
        run(&useradd_argv(b)).map_err(|e| format!("could not create the {PG_USER} account: {e}"))?;
    }
    for (dir, mode) in dirs(b) {
        fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).map_err(|e| format!("chmod {}: {e}", dir.display()))?;
        run(&["chown".into(), "-h".into(), format!("{PG_USER}:{PG_USER}"), dir.display().to_string()])
            .map_err(|e| format!("chown {}: {e}", dir.display()))?;
    }
    let mut initdb = vec!["runuser".to_string(), "-u".into(), PG_USER.into(), "--".into()];
    initdb.extend(initdb_argv(b));
    run(&initdb).map_err(|e| format!("initdb failed: {e}"))?;
    for (file, body) in [("pg_hba.conf", pg_hba()), ("pg_ident.conf", pg_ident(crate::install_manifest::service_user()))] {
        let path = b.data().join(file);
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|e| format!("writing {}: {e}", path.display()))?;
        f.write_all(body.as_bytes()).map_err(|e| format!("writing {}: {e}", path.display()))?;
        run(&["chown".into(), format!("{PG_USER}:{PG_USER}"), path.display().to_string()])
            .map_err(|e| format!("chown {}: {e}", path.display()))?;
    }
    fs::write(PG_UNIT_PATH, postgres_unit(b)).map_err(|e| format!("writing {PG_UNIT_PATH}: {e}"))?;
    crate::service::reload_definitions();
    if !crate::service::start(PG_UNIT).unwrap_or(false) || !wait_ready(b) {
        return Err(format!("the bundled Postgres didn't start; see {}", crate::service::log_command(PG_UNIT, Some(50))));
    }
    Ok(())
}

/// Roles, database, settings, restore, pgvector, logins and the count check.
fn fill_cluster(distro: &Cluster, b: &Bundled, dump: &Path) -> Result<(), String> {
    let new = b.cluster();
    for statement in sql(distro, "postgres", ROLES_SQL)?.lines().filter(|l| !l.trim().is_empty()) {
        sql(&new, "postgres", statement).map_err(|e| format!("making the roles failed at `{statement}`: {e}"))?;
    }
    sql(&new, "postgres", "CREATE DATABASE virtues OWNER virtues").map_err(|e| format!("CREATE DATABASE failed: {e}"))?;
    for (k, v) in DURABILITY_SETTINGS {
        if let Err(e) = sql(&new, "postgres", &format!("ALTER SYSTEM SET {k} = '{v}'")) {
            ui::warn(&format!("Postgres: could not set {k} ({e}); skipping"));
        }
    }
    let _ = sql(&new, "postgres", "SELECT pg_reload_conf()");

    let input = File::open(dump).map_err(|e| format!("opening the dump: {e}"))?;
    let out = new
        .as_superuser("pg_restore")
        .args(["-d", "virtues", "--exit-on-error", "--single-transaction"])
        .stdin(input)
        .output()
        .map_err(|e| format!("could not run pg_restore: {e}"))?;
    if !out.status.success() {
        return Err(format!("the restore failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    // A distro box may have had another pgvector; the restore made the
    // extension at the bundled default, and this brings it to the newest.
    sql(&new, "virtues", "ALTER EXTENSION vector UPDATE").map_err(|e| format!("updating pgvector failed: {e}"))?;

    if let Some(key) = crate::box_env::read(&crate::box_env::installed_path())
        .and_then(|mut env| env.remove("VIRTUES_ENCRYPTION_KEY"))
        .filter(|k| !k.is_empty())
    {
        super::system_repairs::set_bundled_logins(&key, &new).map_err(|e| format!("setting the restricted logins failed: {e}"))?;
    }

    let old_counts = parse_counts(&sql(distro, "virtues", ROW_COUNTS_SQL)?);
    let new_counts = parse_counts(&sql(&new, "virtues", ROW_COUNTS_SQL)?);
    if let Some(wrong) = count_mismatch(&old_counts, &new_counts) {
        return Err(format!("the copy doesn't match the original: {wrong}"));
    }
    ui::ok(&format!("every table matches ({} tables)", old_counts.len()));
    Ok(())
}

/// Put the box back on the distro's Postgres after a failure before the
/// switch: the new cluster goes, since it is only a copy, and the server
/// starts on the database it never left.
fn back_out(b: &Bundled, made_cluster: bool) {
    if made_cluster {
        crate::service::disable_now(PG_UNIT);
        let _ = fs::remove_file(PG_UNIT_PATH);
        crate::service::reload_definitions();
        let _ = fs::remove_dir_all(b.data());
    }
    let _ = crate::service::start("virtues");
}

pub async fn move_to_bundled() -> Result<(), crate::Error> {
    if crate::install_manifest::platform() != crate::install_manifest::Platform::Linux {
        return Err(refuse("This moves a Linux box off the distro's Postgres. Other systems always run the bundled one."));
    }
    if !crate::service::running_as_root() {
        return Err(refuse("This changes the database the server runs on. Run it with sudo."));
    }
    let Some(manifest) = crate::install_manifest::get().as_ref() else {
        return Err(refuse("This machine has no install.json that root owns, so it isn't an install this can move."));
    };
    let _lock = super::update::acquire_lock()?;
    let distro = crate::database::cluster::get();
    let b = Bundled::linux(&crate::paths::install_prefix());
    let has_files = fs::read_dir(b.data()).is_ok_and(|mut d| d.next().is_some());
    let version = sql(&distro, "postgres", "SHOW server_version_num").ok();
    if let Some(why) = refusal(manifest.postgres.as_ref().is_some_and(|p| p.bundled), version.as_deref(), has_files) {
        return Err(refuse(why));
    }
    let server_unit = fs::read_to_string(SERVER_UNIT_PATH).map_err(|e| refuse(format!("reading {SERVER_UNIT_PATH}: {e}")))?;
    let Some(new_server_unit) = retarget_server_unit(&server_unit, &b) else {
        return Err(refuse(format!("{SERVER_UNIT_PATH} has no Postgres wait this knows how to change. Nothing was changed.")));
    };
    let database_url_before = crate::box_env::read(&crate::box_env::installed_path())
        .and_then(|mut env| env.remove("DATABASE_URL"))
        .unwrap_or_default();

    let size: u64 = sql(&distro, "postgres", "SELECT pg_database_size('virtues')")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .ok_or_else(|| refuse("Couldn't read the database's size, so free space can't be checked. Nothing was changed."))?;
    let (for_dump, for_cluster) = space_needed(size);
    let work = super::update::mkstage()?;
    let work_path: &Path = work.as_ref();
    super::update::ensure_space(work_path, for_dump, "dump the database")?;
    super::update::ensure_space(Path::new("/var/lib"), for_cluster, "hold the new Postgres cluster")?;

    ensure_bundle(&b).await?;

    ui::step("stopping the server…");
    crate::service::stop("virtues");
    ui::step("dumping the database from the distro's Postgres…");
    let dump = work_path.join("virtues.dump");
    let dumped = (|| -> Result<(), String> {
        let file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&dump).map_err(|e| e.to_string())?;
        let out = distro
            .as_superuser("pg_dump")
            .args(["-Fc", "-d", "virtues"])
            .stdout(file)
            .output()
            .map_err(|e| format!("could not run pg_dump: {e}"))?;
        out.status.success().then_some(()).ok_or_else(|| String::from_utf8_lossy(&out.stderr).trim().to_string())
    })();
    if let Err(e) = dumped {
        back_out(&b, false);
        return Err(refuse(format!("The dump failed ({e}). The server is back on the distro's Postgres.")));
    }

    ui::step(&format!("making the bundled cluster in {PG_ROOT}…"));
    if let Err(e) = make_cluster(&b) {
        back_out(&b, true);
        return Err(refuse(format!("Making the bundled cluster failed ({e}). The server is back on the distro's Postgres.")));
    }
    ui::step("restoring and checking every table…");
    if let Err(e) = fill_cluster(&distro, &b, &dump) {
        back_out(&b, true);
        return Err(refuse(format!(
            "The copy into the bundled Postgres failed ({e}). The server is back on the distro's Postgres, and \
             the new cluster was removed."
        )));
    }

    ui::step("switching the server onto the bundled Postgres…");
    let record = MoveRecord { database_url_before, server_unit_before: server_unit, moved_at: chrono::Utc::now() };
    fs::write(MOVE_RECORD, serde_json::to_vec_pretty(&record).expect("serializes"))
        .map_err(|e| refuse(format!("writing {MOVE_RECORD}: {e}")))?;
    crate::box_env::edit(&crate::box_env::installed_path(), &[("DATABASE_URL", database_url(&b))], &[])?;
    crate::install_manifest::record_postgres(Some(manifest_entry(&b)))
        .map_err(|e| refuse(format!("writing install.json: {e}")))?;
    fs::write(SERVER_UNIT_PATH, new_server_unit).map_err(|e| refuse(format!("writing {SERVER_UNIT_PATH}: {e}")))?;
    crate::service::reload_definitions();
    crate::service::enable(PG_UNIT);
    crate::service::disable_now(DISTRO_UNIT);
    let _ = crate::service::start("virtues");
    if !super::update::wait_healthy(super::update::service_port()).await {
        ui::warn(&format!(
            "The server didn't answer after the switch. {} shows why, and `sudo virtues postgres move-to-bundled --undo` switches back.",
            crate::service::log_command("virtues", Some(50))
        ));
        return Ok(());
    }
    ui::ok("the server runs on the bundled Postgres");
    ui::skip(&format!(
        "The distro's Postgres is stopped and turned off, with its cluster in {DISTRO_CLUSTER}. \
         `sudo virtues postgres move-to-bundled --undo` switches back while it is there; to remove it, \
         uninstall the postgresql-18 packages with your package manager and delete {DISTRO_CLUSTER}."
    ));
    Ok(())
}

pub async fn undo() -> Result<(), crate::Error> {
    if !crate::service::running_as_root() {
        return Err(refuse("This changes the database the server runs on. Run it with sudo."));
    }
    let raw = fs::read(MOVE_RECORD)
        .map_err(|_| refuse("This box wasn't moved with move-to-bundled, so there is nothing to undo."))?;
    let record: MoveRecord = serde_json::from_slice(&raw).map_err(|e| refuse(format!("{MOVE_RECORD} is unreadable: {e}")))?;
    if !Path::new(DISTRO_CLUSTER).join("PG_VERSION").exists() {
        return Err(refuse(format!(
            "The distro's cluster at {DISTRO_CLUSTER} is gone, so there is nothing to switch back to. Nothing was changed."
        )));
    }
    let _lock = super::update::acquire_lock()?;
    ui::step("stopping the server and the bundled Postgres…");
    crate::service::stop("virtues");
    crate::service::disable_now(PG_UNIT);
    crate::service::enable(DISTRO_UNIT);
    if !crate::service::start(DISTRO_UNIT).unwrap_or(false) {
        crate::service::enable(PG_UNIT);
        let _ = crate::service::start(PG_UNIT);
        let _ = crate::service::start("virtues");
        return Err(refuse("The distro's Postgres didn't start, so the server stays on the bundled one."));
    }
    fs::write(SERVER_UNIT_PATH, &record.server_unit_before).map_err(|e| refuse(format!("writing {SERVER_UNIT_PATH}: {e}")))?;
    crate::service::reload_definitions();
    crate::box_env::edit(&crate::box_env::installed_path(), &[("DATABASE_URL", record.database_url_before.clone())], &[])?;
    crate::install_manifest::record_postgres(None).map_err(|e| refuse(format!("writing install.json: {e}")))?;
    let _ = fs::remove_file(MOVE_RECORD);
    let _ = crate::service::start("virtues");
    ui::ok("the server runs on the distro's Postgres again");
    ui::warn(&format!(
        "What the server wrote since {} is in the bundled cluster at {PG_ROOT}, which is left in place, and not in the distro's.",
        record.moved_at.format("%Y-%m-%d %H:%M UTC")
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled() -> Bundled {
        Bundled::linux(Path::new("/usr/local"))
    }

    /// The installer's own source, so the cluster this makes is the one a
    /// new install makes.
    const INSTALLER_POSTGRES: &str = include_str!("../../../tools/virtues-installer/src/platform/postgres.rs");
    const INSTALLER_INSTALL: &str = include_str!("../../../tools/virtues-installer/src/install.rs");
    const INSTALLER_LINUX: &str = include_str!("../../../tools/virtues-installer/src/platform/linux.rs");

    #[test]
    fn the_cluster_is_made_the_way_the_installer_makes_it() {
        for rule in pg_hba().lines().filter(|l| l.starts_with("local")) {
            let generic = rule.replace(PG_USER, "{postgres_user}");
            assert!(INSTALLER_POSTGRES.contains(&format!("{generic}\\n")), "the installer's pg_hba lacks `{generic}`");
        }
        assert!(INSTALLER_POSTGRES.contains("virtues {service_user} virtues\\n"));
        for flag in &initdb_argv(&bundled())[3..] {
            assert!(INSTALLER_POSTGRES.contains(&format!("\"{flag}\"")), "initdb flag {flag}");
        }
        assert!(INSTALLER_POSTGRES.contains("\"listen_addresses=\""));
        assert!(INSTALLER_INSTALL.contains(POSTGRES_UNIT_TEMPLATE), "the Postgres unit template drifted");
        for (k, v) in DURABILITY_SETTINGS {
            assert!(INSTALLER_INSTALL.contains(&format!("(\"{k}\", \"{v}\")")), "{k}");
        }
        for arg in ["\"--system\"", "\"--user-group\"", "\"--no-create-home\"", "\"/usr/sbin/nologin\""] {
            assert!(INSTALLER_LINUX.contains(arg), "useradd {arg}");
        }
        for key in ["\"bundled\": true", "\"bin_dir\"", "\"data_dir\"", "\"socket_dir\"", "\"os_user\"", "\"root\"", "\"unit\""] {
            assert!(INSTALLER_POSTGRES.contains(key), "manifest key {key}");
        }
        assert!(INSTALLER_INSTALL.contains("ExecStartPre=/bin/sh -c 'until __PG_READY__ -d virtues -U virtues -t 1 >/dev/null 2>&1; do sleep 1; done'"));
    }

    #[test]
    fn the_layout_matches_the_manifest_core_reads() {
        let b = bundled();
        let entry = manifest_entry(&b);
        let parsed: crate::install_manifest::PostgresManifest = serde_json::from_value(entry).unwrap();
        assert!(parsed.bundled);
        assert_eq!(parsed.socket_dir, Some(PathBuf::from("/var/lib/virtues-postgres/run")));
        assert_eq!(database_url(&b), "postgres://virtues@%2Fvar%2Flib%2Fvirtues-postgres%2Frun/virtues");
        assert_eq!(
            server_argv(&b),
            [
                "/usr/local/share/virtues/postgres/18/bin/postgres",
                "-D",
                "/var/lib/virtues-postgres/data",
                "-k",
                "/var/lib/virtues-postgres/run",
                "-c",
                "listen_addresses="
            ]
        );
        assert!(postgres_unit(&b).contains("User=virtues-postgres\n"));
        assert!(postgres_unit(&b).contains("RequiresMountsFor=/var/lib/virtues-postgres\n"));
        assert_eq!(dirs(&b).map(|(_, m)| m), [0o711, 0o700, 0o711]);
    }

    #[test]
    fn the_server_unit_waits_for_the_bundled_postgres() {
        let distro = "[Unit]\nAfter=postgresql.service network-online.target\nWants=postgresql.service network-online.target\n\n[Service]\nExecStartPre=/bin/sh -c 'until pg_isready -h /var/run/postgresql -d virtues -U virtues -t 1 >/dev/null 2>&1; do sleep 1; done'\nExecStart=/usr/local/bin/virtues server --host [::] --port 8000\n";
        let moved = retarget_server_unit(distro, &bundled()).unwrap();
        assert!(moved.contains("After=virtues-postgres.service network-online.target\n"));
        assert!(moved.contains("Wants=virtues-postgres.service network-online.target\n"));
        assert!(moved.contains("until /usr/local/share/virtues/postgres/18/bin/pg_isready -h /var/lib/virtues-postgres/run -d virtues"));
        assert!(!moved.contains("/var/run/postgresql"));
        assert!(moved.contains("ExecStart=/usr/local/bin/virtues server"));
        assert_eq!(retarget_server_unit("[Service]\nExecStart=/x\n", &bundled()), None);
    }

    #[test]
    fn it_refuses_every_box_it_cant_move() {
        assert!(refusal(true, Some("180001"), false).unwrap().contains("already runs the bundled"));
        assert!(refusal(false, None, false).unwrap().contains("didn't answer"));
        assert!(refusal(false, Some("170005"), false).unwrap().contains("version 170005"));
        assert!(refusal(false, Some("180001"), true).unwrap().contains("already has files"));
        assert_eq!(refusal(false, Some("180001\n"), false), None);
        let gib = 1024 * 1024 * 1024;
        assert_eq!(space_needed(10 * gib), (11 * gib, 21 * gib));
    }

    #[test]
    fn counts_are_compared_table_by_table() {
        let old = parse_counts("public.a|3\npublic.b|0\napplet_x.t|7\n");
        assert_eq!(old.len(), 3);
        assert_eq!(count_mismatch(&old, &old), None);
        let short = parse_counts("public.a|2\npublic.b|0\n");
        let why = count_mismatch(&old, &short).unwrap();
        assert!(why.contains("public.a has 2 rows instead of 3"), "{why}");
        assert!(why.contains("x.t is missing"), "{why}");
    }

    #[test]
    fn the_undo_record_round_trips() {
        let r = MoveRecord {
            database_url_before: "postgres:///virtues".into(),
            server_unit_before: "[Unit]\n".into(),
            moved_at: chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
        };
        let back: MoveRecord = serde_json::from_slice(&serde_json::to_vec(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }

    /// The count query, as plain SQL against a real database.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_count_query_counts_every_table(pool: sqlx::PgPool) {
        sqlx::query("CREATE TABLE move_probe (id int)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO move_probe SELECT generate_series(1, 3)").execute(&pool).await.unwrap();
        let rows: Vec<String> = sqlx::query_scalar(ROW_COUNTS_SQL).fetch_all(&pool).await.unwrap();
        let counts = parse_counts(&rows.join("\n"));
        assert_eq!(counts.get("public.move_probe"), Some(&3), "{counts:?}");
    }

    /// The role query, against the cluster the tests run on: a role named
    /// like ours, and its membership, come back as statements.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_role_query_makes_our_roles_and_memberships(pool: sqlx::PgPool) {
        let parent = format!("virtues_move_parent_{}", std::process::id());
        let child = format!("virtues_move_child_{}", std::process::id());
        for role in [&parent, &child] {
            let _ = sqlx::query(&format!("DROP ROLE IF EXISTS {role}")).execute(&pool).await;
        }
        sqlx::query(&format!("CREATE ROLE {parent} NOLOGIN")).execute(&pool).await.unwrap();
        sqlx::query(&format!("CREATE ROLE {child} LOGIN")).execute(&pool).await.unwrap();
        sqlx::query(&format!("GRANT {parent} TO {child} WITH ADMIN OPTION")).execute(&pool).await.unwrap();
        let statements: Vec<String> = sqlx::query_scalar(ROLES_SQL).fetch_all(&pool).await.unwrap();
        for role in [&child, &parent] {
            let _ = sqlx::query(&format!("DROP ROLE IF EXISTS {role}")).execute(&pool).await;
        }
        assert!(statements.contains(&format!("CREATE ROLE {parent} NOLOGIN NOCREATEDB NOCREATEROLE INHERIT")), "{statements:?}");
        assert!(statements.contains(&format!("CREATE ROLE {child} LOGIN NOCREATEDB NOCREATEROLE INHERIT")));
        assert!(statements.contains(&format!("GRANT {parent} TO {child} WITH ADMIN OPTION")));
        assert!(statements.iter().all(|s| !s.contains("SUPERUSER")));
    }
}
