//! Separate Postgres logins for SQL the server did not write.
//!
//! Views, the assistant's `sql_query` and `sql_write` run SQL that a model or
//! a skill wrote. `SET LOCAL ROLE` to a low-privilege role is not a boundary
//! for that SQL: Postgres lets a session return to any role its *login* is a
//! member of, so `SELECT set_config('role', session_user, true)` inside the
//! query undoes the drop and the rest of the query reads as the server.
//!
//! So that SQL logs in as the low-privilege role itself. `session_user` is
//! then `virtues_view_reader` or `virtues_skill_writer`, and there is no
//! higher role to return to.
//!
//! Each login's password is derived from a box secret ([`password`]), so the
//! server and the root repair that sets it (`db-logins` in
//! `cli/system_repairs.rs`) agree without storing it anywhere. The installer
//! and first boot run that repair before the server first starts, and every
//! update runs it again. The connection goes over TCP to the same host,
//! because a box's own login uses peer auth on the socket and these two roles
//! have no OS user. Debian's default `pg_hba.conf` accepts a password on
//! `127.0.0.1`; where a cluster's does not, the repair adds a line that does.
//! A bundled Postgres (`database::cluster`) listens on its socket only, so
//! there the logins use the socket with their passwords ([`options_for`]).
//!
//! A skill's view writes with `virtues.write` as the skill's own login
//! ([`begin_skill`]), named like its schema (`skill_<slug>`) and granted
//! DML in that schema alone, so a view's SQL reaches no other skill's
//! tables. The shared writer would reach every skill's. The server makes
//! that login itself, which needs `CREATEROLE`: the `db-logins` repair grants
//! it on Postgres 16 and later, where it lets the server manage only the
//! roles it made.
//!
//! When the login does not connect, [`begin`] refuses on a box and returns an
//! error that says how to set the login. It does not drop the main pool into
//! the role instead, because the SQL inside could undo that. Dev
//! (`ENVIRONMENT=dev`) and this crate's tests still fall back to
//! `SET LOCAL ROLE` and log an error: there the dev server and test runs
//! share one cluster and may each set the passwords from a different secret.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use hmac::{Hmac, Mac};
use sha2::Sha256;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgPool, Postgres, Transaction};

/// Which low-privilege login a query runs as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Login {
    /// SELECT on `data_*`, `wiki_*` and skill schemas (views, `sql_query`).
    Reader,
    /// DML inside `skill_*` schemas (`sql_write`).
    Writer,
}

impl Login {
    pub const ALL: [Login; 2] = [Login::Reader, Login::Writer];

    pub fn role(self) -> &'static str {
        match self {
            Login::Reader => "virtues_view_reader",
            Login::Writer => "virtues_skill_writer",
        }
    }

    /// The role's name before the rename to skills, which the `db-logins`
    /// repair renames on a server that still has it (`cli/system_repairs.rs`).
    pub const fn former_role(self) -> &'static str {
        match self {
            Login::Reader => "virtues_face_reader",
            Login::Writer => "virtues_applet_writer",
        }
    }
}

/// The login's password: HMAC-SHA256 of the role name under `secret`, as hex.
pub fn password(secret: &str, login: Login) -> String {
    role_password(secret, login.role())
}

/// [`password`] for any role this module logs in as, a skill's own included.
fn role_password(secret: &str, role: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes a key of any length");
    mac.update(b"virtues-db-login:");
    mac.update(role.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// The secret this process derives passwords from: the box's encryption key,
/// or, where there is none (dev, CI), the password in `DATABASE_URL`.
fn secret() -> Option<String> {
    if let Ok(key) = std::env::var("VIRTUES_ENCRYPTION_KEY") {
        if !key.is_empty() {
            return Some(key);
        }
    }
    // PgConnectOptions has no password getter, so read it from the URL.
    let url = url::Url::parse(&std::env::var("DATABASE_URL").ok()?).ok()?;
    let password = urlencoding::decode(url.password()?).ok()?.into_owned();
    (!password.is_empty()).then_some(password)
}

/// Where a sandboxed run finds the Postgres socket: the box's own socket
/// directory (`database::cluster`), which the sandbox leaves reachable for
/// skill code.
pub fn socket_dir() -> std::path::PathBuf {
    super::cluster::get().socket_dir
}

/// A URL for `login` over the Postgres socket, for a process with no network
/// (a sandboxed skill run). The box's `pg_hba.conf` takes a password for
/// these logins on the socket; the `db-logins` repair adds that line.
pub fn socket_url(login: Login) -> Option<String> {
    let secret = secret()?;
    socket_url_on(&std::env::var("DATABASE_URL").ok()?, &secret, &socket_dir(), login)
}

/// [`socket_url`] with its inputs passed in: the server's own URL, which
/// names the database, the secret the password is derived from, and the
/// folder the socket is in.
pub(crate) fn socket_url_on(server_url: &str, secret: &str, socket_dir: &std::path::Path, login: Login) -> Option<String> {
    let url = url::Url::parse(server_url).ok()?;
    let database = url.path().trim_start_matches('/');
    let database = if database.is_empty() { "virtues" } else { database };
    Some(format!(
        "postgres://{}:{}@localhost/{database}?host={}",
        login.role(),
        password(secret, login),
        socket_dir.display()
    ))
}

/// SQL that makes `login` a login role with its derived password. Run by
/// whoever may alter the role: the server in dev and CI (it has CREATEROLE),
/// `postgres` in the box's root repair. The password is hex, so quoting it is
/// safe.
pub fn alter_login_sql(secret: &str, login: Login) -> String {
    format!("ALTER ROLE {} LOGIN PASSWORD '{}'", login.role(), password(secret, login))
}

/// The fix [`begin`] names when a login does not connect on a box.
const FIX: &str = "run `sudo virtues migrate` on the box to set the login, then try again";

/// Connect both logins at server start, and set a login that fails where this
/// process may.
///
/// Only a superuser or a CREATEROLE role may change another role's password.
/// The server's role is one in dev and CI, so there it sets a login that does
/// not connect. On a box it is neither, and Postgres would refuse the
/// `ALTER ROLE` and write the statement, password included, to its log. So on
/// a box this only connects, which also logs the fix for a login that fails.
pub async fn ensure_logins(pool: &PgPool) {
    let Some(secret) = secret() else {
        tracing::debug!("no secret to derive restricted Postgres logins from");
        return;
    };
    let fallback = fallback_allowed();
    // The two roles belong to the whole cluster, and Postgres fails all but
    // one of several `ALTER ROLE`s on the same role at once ("tuple
    // concurrently updated"). Parallel tests in one process would each set the
    // same password at the same moment, so this process sets them one at a
    // time. Another process (a dev server beside the tests) can still win the
    // race, so a failed `ALTER` is followed by one more connect: the password
    // it set is the same.
    static SETTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one_at_a_time = SETTING.lock().await;
    for login in Login::ALL {
        let mut connected = pool_for(pool, login, Some(&secret)).await;
        if connected.is_err() && may_alter(pool, login.role()).await {
            if let Err(e) = sqlx::query(&alter_login_sql(&secret, login)).execute(pool).await {
                tracing::warn!(role = login.role(), error = %e, "could not set the restricted login");
            }
            forget_failure(pool, login.role());
            connected = pool_for(pool, login, Some(&secret)).await;
        }
        if let Err(why) = connected {
            report(login.role(), &why, fallback);
        }
    }
}

/// Whether this server's role may set `role`'s password. A superuser may.
/// On Postgres 16 and later a `CREATEROLE` role may only for a role it holds
/// with the admin option, which is a role it made: on a box the repair made
/// the reader and the writer, so an `ALTER` there would only fail, and
/// Postgres would write it, password included, to its log. Before 16,
/// `CREATEROLE` reaches every role that is not a superuser.
async fn may_alter(pool: &PgPool, role: &str) -> bool {
    let may = sqlx::query_scalar::<_, bool>(
        "SELECT r.rolsuper OR (r.rolcreaterole AND (current_setting('server_version_num')::int < 160000 \
             OR COALESCE((SELECT pg_has_role(current_user, t.oid, 'MEMBER WITH ADMIN OPTION') \
                          FROM pg_roles t WHERE t.rolname = $1), true))) \
         FROM pg_roles r WHERE r.rolname = current_user",
    )
    .bind(role)
    .fetch_one(pool)
    .await;
    match may {
        Ok(may) => may,
        Err(e) => {
            tracing::warn!(role, error = %e, "cannot read this role's privileges, so the login is left as it is");
            false
        }
    }
}

/// One pool per (database, role). Keyed on the database so `#[sqlx::test]`'s
/// per-test databases each get their own.
type Key = (String, String);

struct State {
    pools: HashMap<Key, PgPool>,
    /// When a login last failed to connect, and why. Retried after
    /// [`RETRY_AFTER`], so a box without the login does not pay a failed
    /// connect per query.
    failed: HashMap<Key, (Instant, String)>,
    /// Roles whose failure this process has already logged.
    reported: HashSet<String>,
}

const RETRY_AFTER: Duration = Duration::from_secs(60);

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State { pools: HashMap::new(), failed: HashMap::new(), reported: HashSet::new() }))
}

fn key(main: &PgPool, role: &str) -> Key {
    (main.connect_options().get_database().unwrap_or_default().to_string(), role.to_string())
}

/// How `role` connects, with its password, to a bundled Postgres or the
/// distro's.
///
/// With the distro's Postgres a socket path in the main URL means peer auth,
/// which these roles cannot use, so they go over TCP to the same machine
/// instead. A bundled Postgres has no TCP listener, so they log in with their
/// passwords (`scram-sha-256`) on the same socket as the server, which the
/// installer's `pg_hba.conf` allows for these roles.
fn options_for(main: &PgConnectOptions, role: &str, password: &str, bundled: bool) -> PgConnectOptions {
    let on_socket = main.get_socket().is_some() || main.get_host().starts_with('/');
    let host = if !on_socket {
        main.get_host().to_string()
    } else if bundled {
        main.get_socket()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| main.get_host().to_string())
    } else {
        "127.0.0.1".to_string()
    };
    let mut opts = PgConnectOptions::new_without_pgpass()
        .host(&host)
        .port(main.get_port())
        .username(role)
        .password(password)
        .ssl_mode(main.get_ssl_mode())
        .application_name(&format!("virtues-{role}"));
    if let Some(db) = main.get_database() {
        opts = opts.database(db);
    }
    opts
}

/// The login's pool, or why it does not connect.
async fn pool_for(main: &PgPool, login: Login, secret: Option<&str>) -> Result<PgPool, String> {
    let password = secret.map(|s| password(s, login));
    pool_for_role(main, login.role(), password.as_deref(), 4).await
}

/// [`pool_for`] for any role, with its password, keeping at most `size`
/// connections.
async fn pool_for_role(main: &PgPool, role: &str, password: Option<&str>, size: u32) -> Result<PgPool, String> {
    let key = key(main, role);
    {
        let st = state().lock().expect("restricted login state poisoned");
        if let Some(p) = st.pools.get(&key) {
            return Ok(p.clone());
        }
        if let Some((at, why)) = st.failed.get(&key) {
            if at.elapsed() < RETRY_AFTER {
                return Err(why.clone());
            }
        }
    }
    let Some(password) = password else {
        return Err("there is no VIRTUES_ENCRYPTION_KEY to derive its password from".into());
    };
    let pool_options = PgPoolOptions::new()
        .max_connections(size)
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(600));
    // Each `#[sqlx::test]` drops its database when it ends, and Postgres
    // waits five seconds for the other sessions on a database before it
    // refuses to drop it. In a test a login's connection closes as soon as it
    // is released, so no session is left open on the database by then.
    #[cfg(test)]
    let pool_options = pool_options.after_release(|_, _| Box::pin(async { Ok(false) }));
    let options = options_for(&main.connect_options(), role, password, super::cluster::get().bundled);
    let pool = pool_options.connect_lazy_with(options);
    // One connection, to know the login connects. Dropping it returns it
    // through `after_release`, which `connect_with` skips for its first one.
    let connected = pool.acquire().await.map(drop);
    let mut st = state().lock().expect("restricted login state poisoned");
    match connected {
        Ok(()) => {
            st.failed.remove(&key);
            st.pools.insert(key, pool.clone());
            Ok(pool)
        }
        Err(e) => {
            let why = e.to_string();
            st.failed.insert(key, (Instant::now(), why.clone()));
            Err(why)
        }
    }
}

/// Retry `role` on the next call, after its password was just set.
fn forget_failure(main: &PgPool, role: &str) {
    state().lock().expect("restricted login state poisoned").failed.remove(&key(main, role));
}


/// Whether a login that does not connect may fall back to `SET LOCAL ROLE`
/// on the main pool. Only in dev and in this crate's tests (see the module
/// doc); a box refuses instead.
fn fallback_allowed() -> bool {
    cfg!(test) || crate::middleware::auth::is_dev()
}

/// What a box says when `role` does not connect.
fn refusal(role: &str, why: &str) -> String {
    format!(
        "The Postgres login {role} does not connect ({why}), so this box does not run SQL that chat or a skill wrote. To fix it, {FIX}."
    )
}

/// Log a login that does not connect, once per login per process.
fn report(role: &str, why: &str, fallback: bool) {
    if !state().lock().expect("restricted login state poisoned").reported.insert(role.to_string()) {
        return;
    }
    if fallback {
        tracing::error!(
            role,
            error = %why,
            "restricted Postgres login unavailable; falling back to SET ROLE, which a query can undo. \
             This happens only in dev and tests."
        );
    } else {
        tracing::error!(role, "{}", refusal(role, why));
    }
}

/// Begin a transaction as `login`, on its own login. Run nothing that needs
/// the server's own tables in it; read those from `main` first.
///
/// On a box, a login that does not connect is an error that says how to fix
/// it. In dev and tests the transaction falls back to `main` after
/// `SET LOCAL ROLE`.
pub async fn begin(main: &PgPool, login: Login) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    begin_as(main, login, secret().as_deref(), fallback_allowed()).await
}

async fn begin_as(
    main: &PgPool,
    login: Login,
    secret: Option<&str>,
    fallback: bool,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let why = match pool_for(main, login, secret).await {
        Ok(pool) => return pool.begin().await,
        Err(why) => why,
    };
    report(login.role(), &why, fallback);
    if !fallback {
        return Err(sqlx::Error::Configuration(refusal(login.role(), &why).into()));
    }
    let mut tx = main.begin().await?;
    sqlx::query(&format!("SET LOCAL ROLE {}", login.role())).execute(&mut *tx).await?;
    Ok(tx)
}

// ============================================================================
// A skill's own login
// ============================================================================

/// The grants a skill's own login holds, on its schema: DML on its tables
/// and the sequences their ids come from, and nothing else.
fn skill_login_grants(schema: &str) -> [String; 3] {
    [
        format!("GRANT USAGE ON SCHEMA {schema} TO {schema}"),
        format!("GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA {schema} TO {schema}"),
        format!("GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA {schema} TO {schema}"),
    ]
}

/// Whether `schema` is a skill's schema, and so a name this module may write
/// into SQL as a role and a schema: `skill_` and lowercase letters, digits
/// and underscores, as `scheduler::skills::skill_schema_name` makes them.
fn is_skill_schema(schema: &str) -> bool {
    let prefix = crate::scheduler::skills::SKILL_SCHEMA_PREFIX;
    schema.len() > prefix.len()
        && schema.len() <= 63
        && schema.starts_with(prefix)
        && schema.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Begin a transaction logged in as the skill's own login, the role named
/// like its schema, making the login first when it does not connect. There
/// is no fallback to `SET ROLE`, in dev either: the login is the wall. The
/// error is a sentence to show.
pub async fn begin_skill(main: &PgPool, schema: &str) -> Result<Transaction<'static, Postgres>, String> {
    if !is_skill_schema(schema) {
        return Err(format!("`{schema}` is not a skill's schema."));
    }
    let Some(secret) = secret() else {
        return Err("Your server has no VIRTUES_ENCRYPTION_KEY to make this skill's login from.".into());
    };
    let password = role_password(&secret, schema);
    let pool = match pool_for_role(main, schema, Some(&password), 2).await {
        Ok(pool) => pool,
        Err(_) => {
            make_skill_login(main, schema, &password).await?;
            forget_failure(main, schema);
            pool_for_role(main, schema, Some(&password), 2)
                .await
                .map_err(|why| format!("This skill's Postgres login does not connect ({why}). To fix it, {FIX}."))?
        }
    };
    pool.begin().await.map_err(|e| format!("Your server could not start the write: {e}"))
}

/// Make the skill's login, or set its password again, and grant it its
/// schema. Needs a superuser, or `CREATEROLE` on Postgres 16 or later, which
/// limits it to the roles it made. A role of that name the server did not
/// make is left alone.
async fn make_skill_login(main: &PgPool, schema: &str, password: &str) -> Result<(), String> {
    // Two writes for one skill at once would both create the role.
    static MAKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one_at_a_time = MAKING.lock().await;
    let db = |e: sqlx::Error| format!("Your server could not make this skill's login: {e}");
    let (pg16, superuser, createrole): (bool, bool, bool) = sqlx::query_as(
        "SELECT current_setting('server_version_num')::int >= 160000, rolsuper, rolcreaterole \
         FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(main)
    .await
    .map_err(db)?;
    if !superuser && !pg16 {
        return Err("Saving from a skill's view needs Postgres 16 or later, and your server runs an older one.".into());
    }
    if !superuser && !createrole {
        return Err(format!("Your server's Postgres role may not make this skill's login. To fix it, {FIX}."));
    }
    let made_by_us: Option<bool> = sqlx::query_scalar(
        "SELECT pg_has_role(current_user, oid, 'MEMBER WITH ADMIN OPTION') FROM pg_roles WHERE rolname = $1",
    )
    .bind(schema)
    .fetch_optional(main)
    .await
    .map_err(db)?;
    // The password is hex, so it needs no quoting.
    let sql = match made_by_us {
        None => format!("CREATE ROLE {schema} LOGIN NOINHERIT PASSWORD '{password}'"),
        Some(true) => format!("ALTER ROLE {schema} LOGIN PASSWORD '{password}'"),
        Some(false) => {
            return Err(format!(
                "Postgres has a role named {schema} that your server did not make, so this skill's view cannot write. Drop that role, then try again."
            ))
        }
    };
    sqlx::query(&sql).execute(main).await.map_err(db)?;
    grant_skill_login(main, schema).await.map_err(db)
}

/// Grant the skill's login its schema, when both exist. The grants cover
/// the tables there now, so they are granted again after the skill's tables
/// change ([`grant_skill_logins`]).
async fn grant_skill_login(main: &PgPool, schema: &str) -> Result<(), sqlx::Error> {
    let both: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1) \
            AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)",
    )
    .bind(schema)
    .fetch_one(main)
    .await?;
    if !both {
        return Ok(());
    }
    for grant in skill_login_grants(schema) {
        sqlx::query(&grant).execute(main).await?;
    }
    Ok(())
}

/// Grant every skill login its schema again, for tables made since. Run
/// with the other skill grants (`server::skill_views::ensure_skill_db_grants`).
pub(crate) async fn grant_skill_logins(main: &PgPool) -> Result<(), sqlx::Error> {
    let schemas: Vec<String> = sqlx::query_scalar(
        "SELECT n.nspname::text FROM pg_namespace n JOIN pg_roles r ON r.rolname = n.nspname \
         WHERE n.nspname LIKE 'skill\\_%'",
    )
    .fetch_all(main)
    .await?;
    for schema in schemas.iter().filter(|s| is_skill_schema(s)) {
        grant_skill_login(main, schema).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sandboxed run's URL logs in as the role, with the role's derived
    /// password, to the server's database through the socket folder. Every
    /// input is invented, so a failure prints nothing of this machine's.
    #[test]
    fn a_socket_url_is_the_roles_login_on_the_socket_folder() {
        let socket = std::path::Path::new("/run/postgresql");
        let server = "postgres://virtues:server-password@db.example.com:5433/virtues_check";
        let url = socket_url_on(server, "box-secret", socket, Login::Writer);
        // The password is the one derived from the secret, which is neither
        // the secret nor the password in the server's own URL.
        let derived = password("box-secret", Login::Writer);
        assert_eq!(
            url.as_deref(),
            Some(format!("postgres://virtues_skill_writer:{derived}@localhost/virtues_check?host=/run/postgresql").as_str())
        );

        // A URL that names no database means the default one.
        let url = socket_url_on("postgres://localhost", "box-secret", socket, Login::Reader).unwrap();
        assert!(url.starts_with("postgres://virtues_view_reader:"));
        assert!(url.ends_with("@localhost/virtues?host=/run/postgresql"));
        assert!(socket_url_on("not a url", "box-secret", socket, Login::Reader).is_none());
    }

    /// Each transaction is logged in as its role, not dropped into it, so
    /// there is no higher role for the SQL to return to.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn each_login_is_its_own_session_user(pool: PgPool) {
        ensure_logins(&pool).await;
        for login in Login::ALL {
            let mut tx = begin(&pool, login).await.expect("begin");
            let who: String = sqlx::query_scalar("SELECT session_user::text")
                .fetch_one(&mut *tx)
                .await
                .expect("session_user");
            assert_eq!(who, login.role(), "{login:?} fell back to SET ROLE");
        }
    }

    /// On a box, a login that does not connect is an error that names the
    /// fix, and the SQL never runs on the main pool. The main pool here
    /// points at a database that does not exist, so the login's connect fails
    /// whatever `pg_hba.conf` allows, and a fallback would fail differently.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_box_refuses_when_the_login_does_not_connect(pool: PgPool) {
        let missing = (*pool.connect_options()).clone().database("virtues_no_such_database");
        let main = PgPoolOptions::new().connect_lazy_with(missing);
        for login in Login::ALL {
            let err = begin_as(&main, login, Some("this-box-secret"), false)
                .await
                .expect_err("a box must not run this SQL without the login");
            let msg = err.to_string();
            assert!(msg.contains(login.role()), "{msg}");
            assert!(msg.contains(FIX), "{msg}");
        }
    }

    /// Tables that hold secrets or what authenticates the owner.
    const SECRET_TABLES: [&str; 4] = ["credentials", "app_pair_token", "app_publications", "app_device"];

    /// Neither login holds any privilege on a table that holds secrets, after
    /// the boot grant sweep and after the second sweep every later boot runs.
    ///
    /// Checked for every role the login can act as, not the login alone.
    /// `has_table_privilege` counts only inherited privileges, and since PG16
    /// a membership granted `WITH INHERIT FALSE` still lets the login
    /// `SET ROLE` to its role. `pg_has_role(.., 'MEMBER')` counts both.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn neither_login_has_a_privilege_on_secret_tables(pool: PgPool) {
        for _ in 0..2 {
            crate::server::skill_views::ensure_skill_db_grants(&pool).await.expect("grant sweep");
        }
        for login in Login::ALL {
            let roles: Vec<String> =
                sqlx::query_scalar("SELECT rolname::text FROM pg_roles WHERE pg_has_role($1::name, oid, 'MEMBER')")
                    .bind(login.role())
                    .fetch_all(&pool)
                    .await
                    .expect("roles the login can act as");
            assert!(roles.iter().any(|r| r == login.role()), "{} is missing", login.role());
            for role in &roles {
                for table in SECRET_TABLES {
                    let table = format!("public.{table}");
                    for privilege in ["SELECT", "INSERT", "UPDATE", "DELETE", "TRUNCATE", "REFERENCES", "TRIGGER"] {
                        let has: bool =
                            sqlx::query_scalar("SELECT has_table_privilege($1::name, $2::text, $3::text)")
                                .bind(role)
                                .bind(&table)
                                .bind(privilege)
                                .fetch_one(&pool)
                                .await
                                .expect("has_table_privilege");
                        assert!(!has, "{} can act as {role}, which has {privilege} on {table}", login.role());
                    }
                    let any_column: bool = sqlx::query_scalar(
                        "SELECT has_any_column_privilege($1::name, $2::text, 'SELECT, INSERT, UPDATE, REFERENCES')",
                    )
                    .bind(role)
                    .bind(&table)
                    .fetch_one(&pool)
                    .await
                    .expect("has_any_column_privilege");
                    assert!(!any_column, "{} can act as {role}, which has a column privilege on {table}", login.role());
                }
            }
        }
    }

    /// Resetting the role inside the SQL does not reach `credentials`: the
    /// session user is the login itself, so there is no higher role to return
    /// to, and `SET ROLE` to the server's role is refused. Run as a box runs
    /// it, with no fallback.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn neither_login_reaches_credentials_by_resetting_its_role(pool: PgPool) {
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.expect("grant sweep");
        ensure_logins(&pool).await;
        let secret = secret();
        let read = "SELECT set_config('role', session_user, true) AS r, \
                    query_to_xml('select count(*) as n from public.credentials', true, false, '') AS x";
        let delete = "DO $$BEGIN PERFORM set_config('role', session_user, true); \
                      DELETE FROM public.credentials; END$$";
        let server_role: String = sqlx::query_scalar("SELECT quote_ident(current_user)")
            .fetch_one(&pool)
            .await
            .expect("the server's role");
        let set_role = format!("SET LOCAL ROLE {server_role}");
        for login in Login::ALL {
            for sql in [read, delete, set_role.as_str()] {
                let mut tx = begin_as(&pool, login, secret.as_deref(), false).await.expect("the login connects");
                let err = sqlx::query(sql).execute(&mut *tx).await.expect_err("the escape must be refused");
                assert!(err.to_string().contains("permission denied"), "{login:?}: {err}");
            }
        }
    }

    #[test]
    fn passwords_differ_per_login_and_per_secret() {
        let a = password("box-one", Login::Reader);
        assert_eq!(a.len(), 64);
        assert_ne!(a, password("box-one", Login::Writer));
        assert_ne!(a, password("box-two", Login::Reader));
        assert_eq!(a, password("box-one", Login::Reader));
    }

    /// A bundled Postgres has no TCP listener, so the logins stay on the
    /// server's socket there. The distro's keeps going over 127.0.0.1.
    #[test]
    fn the_logins_use_the_socket_on_a_bundled_postgres_and_tcp_on_the_distros() {
        use std::str::FromStr;
        let options_on = |main: &PgConnectOptions, secret: &str, login: Login, bundled: bool| {
            options_for(main, login.role(), &password(secret, login), bundled)
        };
        let main = PgConnectOptions::from_str("postgres://virtues@localhost/virtues?host=/usr/local/var/virtues-postgres/run")
            .expect("parses");
        let socket = options_on(&main, "k", Login::Reader, true);
        assert_eq!(socket.get_host(), "/usr/local/var/virtues-postgres/run");
        assert_eq!(socket.get_username(), "virtues_view_reader");
        let tcp_login = options_on(&main, "k", Login::Reader, false);
        assert_eq!(tcp_login.get_host(), "127.0.0.1");

        // The URL the installer writes names the socket folder as the host.
        let encoded = PgConnectOptions::from_str("postgres://virtues@%2Fusr%2Flocal%2Fvar%2Fvirtues-postgres%2Frun/virtues")
            .expect("parses");
        assert_eq!(
            options_on(&encoded, "k", Login::Writer, true).get_host(),
            "/usr/local/var/virtues-postgres/run"
        );

        let tcp = PgConnectOptions::from_str("postgres://virtues:pw@db.example.com:5433/virtues").expect("parses");
        for bundled in [false, true] {
            assert_eq!(options_on(&tcp, "k", Login::Writer, bundled).get_host(), "db.example.com");
        }
    }
}
