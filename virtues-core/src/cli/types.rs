//! CLI argument types and command structures

use clap::{Parser, Subcommand};

/// Default port: reads NOMAD_PORT_http env var (Nomad host networking),
/// falling back to 8000 for local development.
pub(crate) fn default_port() -> u16 {
    std::env::var("NOMAD_PORT_http")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8000)
}

/// Every command that opens a Postgres pool or reads the `virtues`-owned env
/// file, which `main` runs as the `virtues` service user on a box. Miss one
/// and it runs as the login user, who can read neither: it fails on a role
/// that does not exist (`role "root" does not exist`), or on `DATABASE_URL`
/// unset, before it does anything, a confusing way to say "wrong user".
///
/// The list beside it at the top of `main()` decides the log level for
/// interactive commands, and [`DATA_VERBS`] the data verbs'. When you add a
/// subcommand that touches the database, add it here and to the one that
/// sets its noise floor.
///
/// Deliberately absent: the root-only lifecycle verbs (`update`, `prepare`,
/// `activate`, `auto-update`, `rollback`, `uninstall`, `bringup`), which
/// drive systemd and must not drop
/// privilege.
pub const RUNS_AS_SERVICE_USER: &[&str] = &[
    "init", "pair", "link", "login", "subscribe", "backup", "reset", "status",
    "migrate",
    // `doctor` reads the env file (inference mode) and the DB (reach legs),
    // both `virtues`-owned. Run as another user it can read neither, so it
    // would render the default llama-server guess and "DB unknown": a
    // confident, wrong report.
    "doctor",
    // Each of these opens its own pool before the app path (main.rs) or
    // rides the shared one in `cli::run`.
    "device",
    "reindex",
    "configure-inference",
    "lake-adopt",
    // Reads every table and the lake, both `virtues`-owned.
    "export",
    "volumes",
    // The data verbs (`cli::data`) ride the shared pool too.
    "query",
    "search",
    "schema",
    "write",
    "skill",
    "page",
    // The move to blocks: `--dry-run` reads every page through
    // `DATABASE_URL`, and `--apply` names that database to the server.
    "pages",
];

/// Commands that print what went wrong themselves, as their error or their
/// report, so they log only errors: a tool's own WARN line, or a line per
/// page converted, would say it twice. `cli::data`'s verbs, and the move
/// to blocks, whose report lists every page with notes or a failure.
pub const DATA_VERBS: &[&str] = &[
    "query",
    "search",
    "schema",
    "write",
    "skill",
    "page",
    "pages",
    "agent-key",
    "agent-exec",
    // Its stdout is the MCP stream; the floor keeps stderr quiet too.
    "mcp",
];

#[derive(Parser)]
#[command(name = "virtues")]
#[command(version, about = "Virtues personal data platform CLI", long_about = None)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

/// `virtues device <action>` — the allowlist as a CLI.
#[derive(Subcommand)]
pub enum DeviceCommands {
    /// List the devices currently allowed to reach this box (non-revoked).
    #[command(alias = "list")]
    Ls,

    /// Revoke a device by id — de-allowlists its iroh key so its next dial is
    /// refused, and revokes any credential rows it owns.
    #[command(alias = "revoke")]
    Rm {
        /// The device id (as shown by `virtues device ls`).
        id: String,
    },

    /// Print the pair code to bring a new device onto the allowlist.
    /// Alias for `virtues pair` scoped to the allowlist framing.
    Add,
}

/// `virtues agent-key <action>` — SSH keys for outside agents.
#[derive(Subcommand)]
pub enum AgentKeyCmd {
    /// Let an agent (Claude Code, Codex) reach this box with a key.
    ///
    /// The key goes to its own user, `virtues-agent`, and can run only the
    /// data verbs: query, search, schema, write, skill, page. No shell, no
    /// forwarding, nothing else. Run with sudo.
    Add {
        /// The public key file (`.pub`), or `-` for stdin.
        key: String,
        /// A name for it, shown in `ls` and in the server's audit lines.
        #[arg(long)]
        name: String,
    },

    /// List agent keys.
    #[command(alias = "list")]
    Ls,

    /// Remove an agent key. Its next connection is refused.
    #[command(alias = "revoke")]
    Rm {
        name: String,
    },
}

/// `virtues skill <action>` — read and change the box's skills.
#[derive(Subcommand)]
pub enum SkillCmd {
    /// List skills, with each one's last run.
    #[command(alias = "list")]
    Ls {
        /// Include archived skills (their `until` has been met).
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Show one skill and its last ten runs.
    Get {
        /// The skill id, as `virtues skill ls` shows it.
        id: String,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Create or update a skill from a folder, and turn it on.
    ///
    /// Runs the check first and creates nothing when it finds anything. A
    /// scheduled skill is turned on unless `--off`; one with a prompt and no
    /// daily spend limit gets `max_llm_cost_per_day = 1.00`. Needs the virtues
    /// server running on this machine.
    Put {
        /// The skill folder, or `-` for skill setup's JSON on stdin.
        path: String,
        /// Leave it turned off.
        #[arg(long)]
        off: bool,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Turn a skill on.
    On {
        id: String,
    },

    /// Turn a skill off.
    Off {
        id: String,
    },

    /// Run a skill now. Count limits do not apply; spend limits do.
    Run {
        id: String,
        /// For a skill that works on one day: YYYY-MM-DD.
        #[arg(long)]
        date: Option<String>,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Check a skill against this box without creating anything.
    ///
    /// The same check chat runs before it creates a skill: cron shape, SQL
    /// conditions EXPLAINed, schema DDL dry-run and drift, table names in the
    /// prompt, limit keys. Takes a skill folder (`manifest.toml`,
    /// `face/index.html`, `schema/NNNN_*.sql`) or `-` for skill setup's
    /// JSON arguments on stdin. Exits 1 when there are findings.
    Check {
        /// The skill folder, or `-` for JSON on stdin.
        path: String,
        #[command(flatten)]
        out: OutputArgs,
    },
}

/// `virtues page <action>` — read and write pages.
#[derive(Subcommand)]
pub enum PageCmd {
    /// Create a page. Its markdown comes from stdin when stdin is piped.
    New {
        /// The page title.
        title: String,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Edit a page through the live document, so an open editor sees the
    /// change.
    ///
    /// A markdown page takes `--find` and `--replace`. A block page takes
    /// ops on the block ids `page get --blocks` prints, with the base it
    /// prints: `--ops` for a JSON array of {op, id, html}, or one op with
    /// `--op`, `--block` and `--html`. An append needs no base. All or
    /// none: a refused edit writes nothing, says why, and exits 1. Either
    /// way it prints, with ids, the blocks the base on stderr has learned:
    /// those it wrote as the page holds them now, or those a refusal is
    /// about. Write the next edit from those, not from an older copy.
    #[command(group(clap::ArgGroup::new("change").required(true).args(["find", "ops", "op"])))]
    Edit {
        /// The page id.
        id: String,
        /// A markdown page: the exact text to find, as the markdown reads.
        #[arg(long, requires = "replace")]
        find: Option<String>,
        /// What to put in its place, or `-` for stdin.
        #[arg(long, requires = "find")]
        replace: Option<String>,
        /// A block page: the base from `page get --blocks` or the last edit.
        #[arg(long)]
        base: Option<String>,
        /// A block page: a file holding the ops as a JSON array, or `-` for
        /// stdin.
        #[arg(long, conflicts_with_all = ["op", "find"])]
        ops: Option<String>,
        /// A block page: one op. replace, insert-after, insert-before,
        /// delete or append.
        #[arg(long, value_parser = parse_op, conflicts_with = "find")]
        op: Option<String>,
        /// The id of the block the op names.
        #[arg(long, requires = "op", conflicts_with_all = ["ops", "find"])]
        block: Option<String>,
        /// The op's HTML, whole blocks such as <p>…</p>, or `-` for stdin.
        #[arg(long, requires = "op", conflicts_with_all = ["ops", "find"])]
        html: Option<String>,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Print a page's markdown.
    #[command(group(clap::ArgGroup::new("read_on").args(["after", "ids"])))]
    Get {
        /// The page id.
        id: String,
        /// A block page: its HTML with block ids (or, when long, its
        /// markdown with each block's id above it, as far as one read
        /// holds), and on stderr the base `page edit` takes.
        #[arg(long)]
        blocks: bool,
        /// A long block page: read on after this block, the one the last
        /// read named. Takes that read's `--base`.
        #[arg(long, requires_all = ["blocks", "base"])]
        after: Option<String>,
        /// A block page: these blocks by id, comma-separated, as HTML to
        /// edit: a block shown only as markdown, or one inside a list or
        /// table too long for one read, the list cut down to the way to it.
        /// Takes the last read's `--base`.
        #[arg(long, value_delimiter = ',', requires_all = ["blocks", "base"])]
        ids: Vec<String>,
        /// The base from the last read, for `--after` or `--ids`.
        #[arg(long, requires = "read_on")]
        base: Option<String>,
        #[command(flatten)]
        out: OutputArgs,
    },
}

/// `virtues pages <action>`: every page at once.
#[derive(Subcommand)]
pub enum PagesCmd {
    /// Move every markdown page to blocks.
    ///
    /// `--dry-run` converts each page in memory and reports what converting
    /// it would change, writing no page; it reads the database from here.
    /// `--apply` moves them in the server, which must be running: it keeps
    /// each page as it was in History first, leaves a page that would lose
    /// text in markdown, and closes any editor open on a page it moves.
    /// Both keep a report on the box and print it; `--apply` needs block
    /// pages on, as they are unless VIRTUES_TREE_PAGES=0.
    ///
    /// User pages by default. `--articles` moves wiki articles and day pages
    /// instead: an article nobody has opened moves when it is first opened,
    /// so `--apply` moves the opened ones, and needs block articles turned on
    /// as well (VIRTUES_TREE_ARTICLES=1).
    #[command(group(clap::ArgGroup::new("run").required(true).args(["dry_run", "apply"])))]
    Convert {
        /// Report what converting would change, and write nothing.
        #[arg(long)]
        dry_run: bool,
        /// Move the pages.
        #[arg(long)]
        apply: bool,
        /// Move articles instead of user pages.
        #[arg(long)]
        articles: bool,
        /// With `--dry-run --articles`, write each day page's markdown, its
        /// export and its notes' anchors into this folder, for the readers'
        /// check. They hold the pages' words: keep the folder on scratch
        /// space and delete it after.
        #[arg(long, value_name = "DIR", requires_all = ["dry_run", "articles"])]
        texts: Option<std::path::PathBuf>,
        #[command(flatten)]
        out: OutputArgs,
    },
}

/// An op's name as `edit_page` spells it, from the CLI's (`insert-after`)
/// or the tool's (`insert_after`).
fn parse_op(name: &str) -> Result<String, String> {
    let op = name.trim().replace('-', "_");
    match op.as_str() {
        "replace" | "insert_after" | "insert_before" | "delete" | "append" => Ok(op),
        _ => Err("use replace, insert-after, insert-before, delete or append".to_string()),
    }
}

/// The output switch every data verb takes. Without it the verb prints a
/// table on a terminal and tab-separated lines when piped.
#[derive(clap::Args, Clone, Copy)]
pub struct OutputArgs {
    /// Print the tool's JSON result instead of a table.
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Finish a fresh install: run migrations, mint a pair code, print the
    /// handoff. Idempotent — safe to re-run at any time.
    ///
    /// PLUMBING, not a wizard. The account/subscribe/naming conversation this
    /// used to host has moved to the app, because a TTY is the worst available
    /// medium for billing and OAuth. `virtues-installer` execs this as the last
    /// step of `curl virtues.com/sh | sudo sh`; it writes no config of its own
    /// and touches no `.env`.
    ///
    /// (Its help used to describe an interactive wizard that backed up `.env`
    /// before overwriting it, and pointed at an `install.sh` that no longer
    /// exists. It did none of those things.)
    #[command(hide = true)]
    Init,

    /// Pair a device with your server: print a code to enter in the app, then
    /// wait until a device pairs.
    ///
    /// Before the first device pairs this is the server's standing code, which
    /// rotates (minted if none is live). Once a device has
    /// paired it is a fresh one-time code. Either way it prints how long the
    /// code lasts, the server's addresses beside it, and a QR code of the
    /// address and code for the iPhone app. A browser cannot pair (it holds no
    /// iroh key). No `.env` touching, no
    /// prompts. Run it as often as needed. THE one human verb for connecting a
    /// device (agents/build/onboarding.md). `login` and `link` are aliases.
    #[command(alias = "login", alias = "link")]
    Pair {
        /// Print the code and exit immediately instead of waiting for it
        /// to be used (scripts, copy-paste workflows).
        #[arg(long)]
        no_wait: bool,

        /// Print one JSON object on stdout and nothing else:
        /// `{"code":"123456","addresses":["http://<lan ip>:8000",...],"expires_at":"<rfc3339>"}`.
        /// For the installer, which hands the code to the Mac app at the end
        /// of an install. Never waits, with or without `--no-wait`.
        #[arg(long)]
        json: bool,
    },

    /// Manage the devices allowed to reach this box.
    ///
    /// A paired device = a row in `app_device` holding an allowlisted iroh
    /// EndpointId. The allowlist IS the auth boundary: `ls` shows who can reach
    /// the box, `rm` de-allowlists a device (its next dial is refused at the
    /// handshake), and `add` prints a pair code to bring a new device on.
    Device {
        #[command(subcommand)]
        action: DeviceCommands,
    },

    /// Run database migrations
    Migrate {
        /// Check lineage only — apply NOTHING. Diffs the DB's applied
        /// migrations against this binary's embedded set and exits non-zero
        /// on divergence (applied-but-missing or checksum drift). The upgrade
        /// preflight runs this under the STAGED binary before any swap, so a
        /// lineage mismatch is a clean refusal instead of a mid-swap brick.
        #[arg(long)]
        check: bool,
    },

    /// Snapshot the box's state into a single tarball.
    ///
    /// Includes the Postgres database (full `pg_dump`), the data-lake (action
    /// stream archives + drive files in `lake/` under the state root), and the env
    /// file holding the encryption key — required to decrypt credentials in
    /// the DB. Refuses to produce a backup when no env file can be found,
    /// since the result would be an undecryptable dump.
    ///
    /// Because the env file is included, the tarball is **as sensitive as
    /// the box itself**. Store backups with the same care.
    Backup {
        /// Output path. Defaults to
        /// `backups/virtues-<utc-iso>.tar.gz.age` under the state root
        /// (`/var/lib/virtues` on Linux, `/usr/local/var/virtues` on a Mac) — the
        /// archive is `tar -> gzip -> age`, so the `.age` is not decoration.
        #[arg(long)]
        output: Option<std::path::PathBuf>,

        /// Overwrite an existing file at the output path.
        #[arg(long)]
        force: bool,

        /// Produce a backup even when no encryption key can be found. The
        /// resulting tarball CANNOT decrypt its own database — only useful
        /// for dev boxes that keep the key elsewhere.
        #[arg(long)]
        allow_missing_key: bool,

        /// Mint this box's backup key and print the recovery secret.
        ///
        /// Run it from a terminal you are watching: the secret is shown once
        /// and cannot be recovered. Nothing else creates it — not a first
        /// backup, and never a scheduled run — because a key minted where
        /// nobody is reading produces archives nobody can ever open.
        #[arg(long, conflicts_with_all = ["verify", "volume", "output"])]
        init_key: bool,

        /// Replace this box's backup key with a new, post-quantum one and
        /// print its recovery secret.
        ///
        /// For a box whose key predates post-quantum keys, or whose recovery
        /// key may have leaked. Archives already written still open only with
        /// the previous recovery key, so keep both.
        #[arg(long, conflicts_with_all = ["verify", "volume", "output", "init_key"])]
        rotate_key: bool,

        /// Verify an existing archive instead of writing one: decrypt it,
        /// re-hash every member, and compare against its manifest.
        ///
        /// Reads nothing else and writes nothing. A backup nobody has ever
        /// opened is a hope; this is the cheap way to stop it being one.
        #[arg(long, value_name = "ARCHIVE", conflicts_with_all = ["output", "volume"])]
        verify: Option<std::path::PathBuf>,

        /// Recovery key file, for `--verify` on an encrypted archive.
        #[arg(long, requires = "verify")]
        key_file: Option<std::path::PathBuf>,

        /// Back up to a registered volume instead of a local file.
        ///
        /// Writes a full archive plus an increment carrying only the lake files
        /// that volume has not already received. `all` targets every registered
        /// volume; one that is not attached is skipped, not an error.
        #[arg(long, value_name = "ID|all")]
        volume: Option<String>,
    },

    /// Restore the box's state from a backup tarball.
    ///
    /// Destructive. The current Postgres DB is dropped + recreated; the lake
    /// directory is replaced; the env file is overwritten. Refuses to run if
    /// the server is running (unless `--force`), or
    /// if the tarball was produced by a binary newer than this one (upgrade
    /// the binary first; we never restore-into-older-schema).
    Restore {
        /// Path to the archive. Omit when using `--from-volume`.
        path: Option<std::path::PathBuf>,

        /// Bypass the "service is running" check. The schema-version + sha256
        /// checks are never bypassable.
        #[arg(long)]
        force: bool,

        /// Restore from a backup drive rather than a single archive: its
        /// newest full archive, then every increment in order.
        ///
        /// Takes a PATH — the mount point, or the box directory on it. Not a
        /// registered volume id: the registry lives in the database being
        /// restored, so on replacement hardware there is nothing to look up.
        #[arg(long, value_name = "PATH", conflicts_with = "path")]
        from_volume: Option<std::path::PathBuf>,

        /// File holding the age recovery key printed when this box took its
        /// first backup.
        ///
        /// Required for encrypted archives. The box keeps only the public half
        /// of that keypair, so it cannot decrypt its own backups — which is
        /// exactly what stops a stolen box from reading them, and why this
        /// cannot be recovered from the box if you lose it.
        #[arg(long)]
        key_file: Option<std::path::PathBuf>,
    },

    /// The Postgres this server runs on.
    Postgres {
        #[command(subcommand)]
        cmd: PostgresCmd,
    },

    /// Show or change where this server keeps its state: the lake, authored
    /// skills, models and the other state folders.
    ///
    /// A location set here is written to install.json and the env file
    /// together, so root commands and the server agree. Requires root.
    Storage {
        #[command(subcommand)]
        cmd: StorageCmd,
    },

    /// Register and inspect backup destinations.
    Volumes {
        #[command(subcommand)]
        cmd: VolumesCmd,
    },

    /// Remove Virtues from this machine (box installs; requires root).
    ///
    /// Probes for every artifact the installer creates and prints the exact
    /// manifest before touching anything. Confirmation = typing this box's
    /// hostname. Shared infra (Postgres server, Avahi) stays; the inference
    /// sidecars (llama-server + units) are ours and go.
    Uninstall {
        /// Keep all data: the state root (env + ENCRYPTION KEY + lake),
        /// the Postgres db/role, and the system user. A later reinstall
        /// picks the box back up. This is the dev-loop tier.
        #[arg(long)]
        keep_data: bool,

        /// Also remove the downloaded GGUF models (`models` in the state root)
        /// when using --keep-data. They re-download on reinstall.
        #[arg(long)]
        purge_models: bool,

        /// Skip the typed-hostname confirmation (scripts/CI). Root is
        /// still required.
        #[arg(long)]
        force: bool,
    },

    /// Wipe this box back to a fresh state (HIDDEN; testing only).
    ///
    /// Default (full): drops all app tables — all data AND the box's identity
    /// (CA, WireGuard keys, paired devices, subscription link) — re-runs
    /// migrations, then clears the data lake. The encryption key + the `vector`
    /// extension are kept. Refuses if the service is running (unless `--force`);
    /// confirmation = typing this box's hostname (unless `--yes`).
    ///
    /// `--keep-data`: just RE-OPEN onboarding — revoke paired devices so the
    /// setup wizard reappears and you re-pair. Keeps your indexed data, sources,
    /// subscription, identity, and schema. Safe to run on a live box.
    #[command(hide = true)]
    Reset {
        /// Re-open onboarding without deleting data: revoke devices only.
        #[arg(long)]
        keep_data: bool,

        /// Skip the confirmation prompt (scripts/CI).
        #[arg(long)]
        yes: bool,

        /// Bypass the "service is running" check (full reset only).
        #[arg(long)]
        force: bool,
    },

    /// Self-update from the latest GitHub Release, via atomic release slots.
    ///
    /// Stages the whole release into `releases/<slot>/`, preflights it (the
    /// staged binary must pass `migrate --check` + a version smoke test),
    /// then activates by flipping the `current` symlink — binary + web +
    /// actions move together. Failures before the flip leave the box
    /// untouched; failures after flip straight back.
    ///
    /// `upgrade` is a hidden alias: releases before the rename only know that
    /// name, and the Mac updater an installer laid down still runs it.
    #[command(alias = "upgrade")]
    Update {
        /// Report the available version without changing anything.
        #[arg(long)]
        check: bool,

        /// Pin to a specific tag (e.g. `v0.1.3`). Defaults to `latest`.
        #[arg(long)]
        version: Option<String>,

        /// Track the staging channel: update to the newest *prerelease* instead
        /// of the latest stable. (Once staging tags are marked prerelease, the
        /// default `latest` follows stable; `--pre` opts into staging.)
        #[arg(long)]
        pre: bool,

        /// Allow installing a version older than the one currently running.
        /// Without this, a downgrade is refused so a stale or tampered "latest"
        /// can't roll the box back to a known-vulnerable build. (No effect with
        /// `--pre`, where the prerelease channel is an explicit opt-in.)
        #[arg(long)]
        force: bool,

        /// Refresh only the named components (comma-separated: `web`,
        /// `actions`) in the CURRENT release — no binary swap, no migration,
        /// no restart. The safe fast path for UI iteration.
        #[arg(long)]
        only: Option<String>,
    },

    /// Show or set the release channel this box follows.
    ///
    /// With no argument, prints the current channel. With one, persists it to
    /// the state root, so `virtues update` follows that line from then on
    /// without needing `--pre` every time — which is the whole point: `--pre`
    /// is a one-off override and forgets itself, so a box meant to track
    /// staging silently drifted back to stable the first time anyone typed a
    /// bare `virtues update`.
    ///
    /// Accepts `stable` or `prerelease` (`pre`, `edge` and `nightly` are taken
    /// as prerelease — they are what people actually type).
    Channel {
        /// The channel to follow. Omit to print the current one.
        channel: Option<String>,
    },

    /// Flip back to the previous release slot and restart.
    ///
    /// The atomic inverse of `update`: one symlink flip restores binary +
    /// web + actions together. Schema is not rolled back (migrations only go
    /// forward); the previous binary tolerates a newer schema.
    Rollback,

    /// Download, verify, and preflight the newest release — without installing.
    ///
    /// The first half of `update`, on its own: the release is staged into its
    /// slot and made to prove itself (`--version` smoke + `migrate --check`),
    /// but `current` is not touched, so the box is byte-identical afterwards
    /// whether this succeeds or fails. `virtues activate` installs the result.
    ///
    /// Costs nothing when there is nothing to do — two small API calls settle
    /// "already on it" before any transfer starts. The box runs this on a
    /// schedule on the stable channel; running it by hand is the same work.
    Prepare {
        /// Re-fetch and re-stage even if the newest build is already staged.
        /// Also skips the migration lineage gate.
        ///
        /// Does NOT re-stage the release this box is already RUNNING: that
        /// resolves to the live slot, and staging starts by deleting it. Use
        /// `update --force` to reinstall in place, which restarts into the
        /// result rather than leaving it half-written underneath a live box.
        #[arg(long)]
        force: bool,
    },

    /// Install the release `prepare` staged: flip, migrate, restart.
    ///
    /// The second half of `update`. Preflights the staged release again first,
    /// because the box's schema may have moved since it was prepared. Fails
    /// cleanly if nothing is staged.
    Activate,

    /// The nightly update pass: `prepare`, then `activate`, on this box's
    /// channel. The server runs this every night unless automatic updates are
    /// turned off in Settings; running it by hand does the same work.
    ///
    /// A release that failed to activate is not retried here — the box waits
    /// for a newer build, or for `virtues activate` by hand.
    AutoUpdate,

    /// Start the HTTP server
    #[command(hide = true)]
    Server {
        /// Host to bind to. Default `[::]` is dual-stack — it accepts IPv4 AND
        /// IPv6, including the WG tunnel's ULA the pairing bundle advertises.
        /// (`0.0.0.0` would be IPv4-only and unreachable over the tunnel.)
        #[arg(long, default_value = "[::]")]
        host: String,

        /// Port to bind to (defaults to NOMAD_PORT_http env var, or 8000)
        #[arg(long, default_value_t = default_port())]
        port: u16,
    },

    /// Show box health: identity (WG keypair), subscription, and paired devices.
    /// The deployment substrate's status command.
    ///
    /// `--json` emits a stable machine-readable summary instead of the human
    /// dashboard. Hand someone this output ("paste me `virtues status --json`")
    /// when triaging — it's the boring-but-complete diagnostic.
    Status {
        /// Emit machine-readable JSON instead of the human-friendly dashboard.
        #[arg(long)]
        json: bool,
    },

    /// Run a read-only SQL query over your data.
    ///
    /// Runs as the same restricted database role chat uses: `data_*` and
    /// `wiki_*` tables, no secrets, 25 seconds at most. Pass `-` to read the
    /// SQL from stdin. `virtues schema` lists what you can query.
    Query {
        /// The SELECT to run, or `-` for stdin.
        sql: String,
        /// Rows to return (max 200).
        #[arg(long, default_value_t = 50)]
        limit: u32,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Search your data by meaning.
    Search {
        /// What to look for.
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
        /// Only records linked to this entity id: `person_…`, `place_…` or
        /// `org_…` (repeatable).
        #[arg(long = "entity")]
        entities: Vec<String>,
        /// Only these domains: document, email, message, calendar, chat,
        /// transaction, transcription, page (repeatable).
        #[arg(long = "domain")]
        domains: Vec<String>,
        /// Only records on or after this date (ISO 8601).
        #[arg(long)]
        after: Option<String>,
        /// Only records before this date (ISO 8601).
        #[arg(long)]
        before: Option<String>,
        /// Results to return (max 50).
        #[arg(long, default_value_t = 10)]
        limit: u32,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// List the tables you can query, or describe some of them.
    Schema {
        /// Tables to describe. With none, lists every queryable table.
        tables: Vec<String>,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Insert, update or delete rows in a skill's own tables.
    ///
    /// Runs as the skill writer role: `skill_*` schemas only, never your
    /// record. Pass `-` to read the SQL from stdin. Needs the virtues server
    /// running on this machine.
    Write {
        /// The statement to run, or `-` for stdin.
        sql: String,
        #[command(flatten)]
        out: OutputArgs,
    },

    /// Manage the SSH keys outside agents use to reach this box.
    AgentKey {
        #[command(subcommand)]
        cmd: AgentKeyCmd,
    },

    /// Serve this box's MCP tools on stdio, for an AI agent.
    ///
    /// Each message is relayed to the server's `/api/mcp` on this machine.
    /// An agent elsewhere reaches it over SSH with an agent key, for example
    /// `ssh virtues-agent@<box> mcp` as its MCP command. Needs the virtues
    /// server running here.
    Mcp,

    /// The forced command behind an agent key. sshd runs it; never by hand.
    #[command(hide = true)]
    AgentExec {
        /// The key's name, from its `authorized_keys` line.
        #[arg(long)]
        key: String,
    },

    /// Read and change the box's skills.
    Skill {
        #[command(subcommand)]
        cmd: SkillCmd,
    },

    /// Read and write pages.
    Page {
        #[command(subcommand)]
        cmd: PageCmd,
    },

    /// Work on every page at once: move markdown pages to blocks.
    Pages {
        #[command(subcommand)]
        cmd: PagesCmd,
    },

    /// Report a crash to the Virtues cloud diagnostic endpoint.
    ///
    /// Invoked by systemd's `ExecStopPost=` hook. Reads `$EXIT_STATUS` and
    /// `$EXIT_CODE` from the unit environment, tails the last 50 journal
    /// lines, and POSTs JSON to `https://atlas.virtues.com/diag/crash`.
    /// Honors `VIRTUES_DIAG=off` in the env file systemd loads
    /// (`virtues.env` in the state root on installer-built boxes) — when
    /// disabled, exits silently with code 0 so systemd doesn't log a failed
    /// post-stop. A Mac has no such hook; there the server reports the
    /// previous run's crash at its next start.
    ///
    /// Never run this by hand. Service-internal hook.
    #[command(hide = true)]
    ReportCrash,

    /// First-boot bringup (non-interactive): run migrations + ensure the box's
    /// identity exists. Idempotent; the appliance runs this headless, DIY too.
    #[command(hide = true)]
    Bringup,

    /// Link this box to a Virtues account, then open a subscription checkout
    /// for it. Prints a QR + URL for the email sign-in, waits for the box to
    /// be linked, then prints the checkout URL; the box never holds a Stripe key.
    ///
    /// A power-user hatch for re-subscribing or dev iteration. In the normal
    /// flow the app's Setup links the account and nobody runs this. (It used to point at `virtues init` as the "full
    /// first-run wizard: config + subscribe + migrate" — init has been
    /// plumbing-only since the account conversation left the TTY.)
    #[command(alias = "claim", hide = true)]
    Subscribe,

    /// Connect this server to an existing Virtues subscription via the
    /// magic-link login flow. Standalone, for retries.
    ///
    /// Hidden power-user command, and the distinction it turns on is worth
    /// keeping straight: `virtues pair` attaches a DEVICE to this box, this
    /// attaches this box to an ACCOUNT. In the normal flow the app's
    /// subscription step links the account and neither is typed.
    #[command(name = "account-login", hide = true)]
    AccountLogin,

    /// Pre-download ML models (embedding, etc.) for offline/Docker use
    #[command(hide = true)]
    WarmModels,

    /// Point search at a different embedding server, or re-validate the current
    /// one after its model changed. With `--embed-url`, switches the box to
    /// that server (e.g. llama.cpp on your GPU) and keeps the index when the
    /// server runs the same model. Without it, re-probes the configured
    /// endpoint and, on a model change, re-embeds from source.
    #[command(name = "configure-inference")]
    ConfigureInference {
        /// Switch search to this embedding server (an OpenAI-style
        /// /v1/embeddings endpoint on this machine, your LAN, or your VPN; a
        /// public address needs HTTPS and asks before your text goes there).
        #[arg(long)]
        embed_url: Option<String>,
        /// Model name sent with every request; Ollama routes by it.
        #[arg(long)]
        embed_model: Option<String>,
        /// Re-embed without the interactive confirmation if the model changed.
        #[arg(long)]
        reembed: bool,
        /// Skip confirmation prompts (scripts/CI).
        #[arg(long)]
        yes: bool,
        /// Go back to the recommended setup: Virtues runs the embedding model
        /// it recommends on this machine's CPU and keeps it current. Search
        /// keeps using your server until the index is rebuilt. Needs sudo.
        #[arg(long, conflicts_with_all = ["embed_url", "embed_model"])]
        recommended: bool,
    },

    /// Write everything your server holds about you as readable files: each
    /// kind of record as JSON lines, pages as Markdown, and the lake's files.
    /// Keys, passwords and sign-ins stay out. The folder is not encrypted.
    Export {
        /// Where to write; it must be new or empty. Defaults to
        /// `exports/virtues-export-<utc>` under the state root on a box.
        folder: Option<std::path::PathBuf>,

        /// Leave out the lake's files (recordings, photos, documents, raw streams).
        #[arg(long)]
        skip_files: bool,
    },

    /// Adopt orphaned media into the lake: recordings written before the lake
    /// existed live outside it (a cwd-relative path bug), so they are invisible to
    /// lake accounting and to any GC. Copies them in, registers them, rewrites the
    /// pointers. Idempotent; leaves the originals in place for you to verify first.
    LakeAdopt {
        /// Report what would be adopted without copying or rewriting anything.
        #[arg(long)]
        dry_run: bool,
    },

    /// Rebuild the derived search index from source with the current model.
    /// Wipes the vector + BM25 index (source data is untouched), resizes the
    /// vector columns to match the model, and re-embeds. Use after an index
    /// schema change (e.g. the halfvec/BM25 upgrade) or to recover a stale index.
    Reindex {
        /// Skip the confirmation prompt (scripts/CI).
        #[arg(long)]
        yes: bool,
    },

    /// Report the inference stack's hardware resolution without downloading:
    /// detected accelerator, whether this build links CUDA, the chosen ONNX
    /// precision, and whether each model is baked or would be downloaded. The
    /// DB-free composability check for appliance-vs-DIY (web status reads the
    /// same `inference_report::resolution_report`).
    Doctor,

    /// Compute novelty scores for all days with events
    #[command(hide = true)]
    ComputeNovelty,

    /// Compute autonomic z-scores for all days with avg_hr data
    #[command(hide = true)]
    ComputeAutonomic,

    /// Annotate events from their own time windows: avg_hr, entities,
    /// source_record_types. Backfills history; safe to re-run (idempotent).
    #[command(hide = true)]
    AnnotateEvents,

    /// Roll a day's 5-minute audio chunks up into conversations, each a run of
    /// speech ended by a pause, and the quiet stretches between them.
    /// Idempotent per day.
    #[command(hide = true)]
    SessionizeAudio {
        /// Date to sessionize (YYYY-MM-DD). Omit for all days with audio.
        #[arg(long)]
        date: Option<String>,
    },

    /// Cut every message conversation into conversation-days and exchanges
    /// again, from its first message. The background pass does this on its own;
    /// this is for a first run or after a change to the rules. Ids carry over.
    #[command(hide = true)]
    SessionizeMessages,

    /// Read the message, email and AI chat conversations that are due, on the
    /// Lite slot, the newest of them in the order they happened: their titles,
    /// summaries and exchange headings, the projects they belong in, and the
    /// tasks they hold, which are offered in the Inbox. Due means quiet for an
    /// hour and not read since it last grew. The `semantic-resolution` skill
    /// does the last two weeks by itself; this reaches further back. Each
    /// conversation is one call, which sends its words to the Lite slot's
    /// provider.
    #[command(hide = true)]
    SummarizeConversations {
        /// Conversations that ended in the last this many days.
        #[arg(long, default_value_t = 14)]
        days: i64,
        /// At most this many conversations.
        #[arg(long, default_value_t = 100)]
        limit: i64,
    },

    /// Check this server's messages against the hypotheses message
    /// conversations rest on: grouping keys per source, the shape of the gaps
    /// between messages, and how much of it recorded sleep covers. Prints
    /// aggregate counts only.
    #[command(hide = true)]
    SessionCheck {
        /// Only the last this many days. Omit for everything.
        #[arg(long)]
        days: Option<i32>,
    },

    /// Label gaps between messages as the same conversation or a new one. Shows
    /// message text on this terminal and keeps the labels on this server.
    #[command(hide = true)]
    LabelGaps {
        /// How many gaps to label this time.
        #[arg(long, default_value_t = 50)]
        count: u32,
    },

    /// Score search against the question set kept on this server.
    #[command(hide = true)]
    SearchEval {
        /// The question set. Defaults to `evals/questions.jsonl` in the state root.
        #[arg(long)]
        set: Option<std::path::PathBuf>,
        /// How many results count.
        #[arg(long, default_value_t = 10)]
        k: u32,
    },

    /// Generate the day's page and 24h event timeline for a date.
    ///
    /// Runs the full nightly chain locally, in production order: roll audio chunks
    /// into sessions → the DETECTIVE (`segment_day_events`, best model) fuses the
    /// dossier of clean rollups into a gapless timeline → scoring (sleep, annotate,
    /// novelty, autonomic, topic) → narration (`narrate_day`) writes the day's
    /// page from its record. Writes `wiki_events` (clearing existing auto events
    /// first; manual events are preserved) and the day's article page. Gaps are
    /// backfilled as "Unknown" to guarantee 00:00–24:00 coverage. Narration writes
    /// a day once and refuses a day that is not over; it says which.
    #[command(hide = true)]
    DaySummary {
        /// Date to summarize (YYYY-MM-DD). Defaults to today in the user's
        /// profile timezone (or local time if no timezone is set).
        #[arg(long)]
        date: Option<String>,
        /// Run ONLY narration (`narrate_day`) — skip sessionize / detective /
        /// scoring, so no NPU or embedder is needed. A day already written
        /// reports so and is not written again; "Rewrite this page", in the
        /// day page's ⋯ menu, is what writes it again.
        #[arg(long)]
        narrate_only: bool,
        /// Force a re-cut of the event timeline (the DETECTIVE) and print it, then
        /// stop — no scoring, no narrative, no embedder. Clears the day's sources
        /// fingerprint so segmentation actually re-runs even if sources are
        /// unchanged. For inspecting detective output / variance in isolation.
        /// With --from and --to, re-cuts a backlog instead and then scores it.
        #[arg(long, conflicts_with = "narrate_only")]
        segment_only: bool,
        /// With --segment-only: the first day of a backlog to re-cut
        /// (YYYY-MM-DD). Every day from --from to --to, oldest first, is re-cut
        /// (one Standard call for each day with enough to cut), then each re-cut
        /// day is annotated and scored again, which needs the embedder.
        #[arg(long, requires_all = ["segment_only", "to"], conflicts_with = "date")]
        from: Option<String>,
        /// With --segment-only: the last day of the backlog, included.
        #[arg(long, requires_all = ["segment_only", "from"], conflicts_with = "date")]
        to: Option<String>,
    },

    /// Run entity resolution (places + people) over the last N hours.
    ///
    /// This is the bridge while the legacy transform-chaining pipeline still
    /// owns clustering. The new actions path (ios_location, etc.) writes
    /// `data_location_point` rows but doesn't chain into place resolution,
    /// so visits don't get created. Use this to manually backfill.
    #[command(hide = true)]
    ResolveEntities {
        /// Lookback window in hours (default: 24)
        #[arg(long, default_value_t = 24)]
        hours: i64,
    },
}

/// `virtues postgres <action>`.
#[derive(Subcommand)]
pub enum PostgresCmd {
    /// Move this Linux box from the distro's Postgres 18 onto the Postgres
    /// the release bundles, which new installs run. Requires root.
    ///
    /// The server stops, its database is copied into a new cluster and checked
    /// table by table, and it starts on the new one. The distro's Postgres is
    /// left in place, stopped and turned off.
    MoveToBundled {
        /// Switch back to the distro's Postgres while its cluster is still
        /// there. What the server wrote since the move stays in the bundled
        /// cluster.
        #[arg(long)]
        undo: bool,
    },
}

/// `virtues storage <action>`.
#[derive(Subcommand)]
pub enum StorageCmd {
    /// Each location, and whether root takes it from install.json or the
    /// default.
    Show,

    /// Point one location somewhere else. Nothing is moved on disk.
    SetPath {
        /// The location, by env key (`STORAGE_PATH`) or by name (`lake`).
        key: String,
        /// Its new absolute path.
        path: std::path::PathBuf,
    },
}

/// `virtues volumes <action>` — the backup destinations, as a CLI.
#[derive(Subcommand)]
pub enum VolumesCmd {
    /// Show every registered destination, whether it is attached, and how old
    /// its newest good backup is.
    #[command(alias = "list")]
    Ls,

    /// Register a mounted filesystem as a backup destination.
    ///
    /// Identity is the filesystem UUID, read from the given path — not the path
    /// itself, which moves between boots. Nothing outside the box's own
    /// subdirectory on that volume is ever read, written, or removed, so the
    /// drive stays usable for whatever else lives on it and never needs
    /// formatting.
    Add {
        /// Any path on the mounted volume, e.g. `/media/backup`.
        path: std::path::PathBuf,

        /// Human label shown in `volumes ls`. Defaults to the mount point.
        #[arg(long)]
        name: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `virtues skill` is the command.
    #[test]
    fn the_skill_command_parses() {
        let cli = <Cli as clap::Parser>::try_parse_from(["virtues", "skill", "ls"]);
        assert!(cli.is_ok(), "{:?}", cli.err());
    }

    /// `virtues update` is the command, and `upgrade` still parses to it:
    /// older releases, the Mac updater and people's scripts use that name.
    #[test]
    fn update_parses_under_both_names() {
        for name in ["update", "upgrade"] {
            let cli = <Cli as clap::Parser>::try_parse_from(["virtues", name, "--check"]);
            assert!(matches!(cli, Ok(Cli { command: Some(Commands::Update { check: true, .. }), .. })), "{name}");
        }
    }

    use super::*;
    use clap::CommandFactory;

    /// Every name in the lists is a subcommand, and the page verbs run as
    /// the service user and log only what they do not print themselves.
    #[test]
    fn the_command_lists_name_real_commands_and_hold_the_page_verbs() {
        let cli = Cli::command();
        let names: Vec<String> = cli
            .get_subcommands()
            .flat_map(|c| std::iter::once(c.get_name().to_string()).chain(c.get_all_aliases().map(str::to_string)))
            .collect();
        for name in RUNS_AS_SERVICE_USER.iter().chain(DATA_VERBS) {
            assert!(names.iter().any(|n| n == name), "`{name}` is no subcommand");
        }
        for verb in ["page", "pages"] {
            assert!(RUNS_AS_SERVICE_USER.contains(&verb), "`{verb}` runs as the service user");
            assert!(DATA_VERBS.contains(&verb), "`{verb}` prints its own report");
        }
    }
}
