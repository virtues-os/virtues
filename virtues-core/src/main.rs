//! Virtues CLI - Command-line interface for the Virtues personal data platform

use std::env;
use virtues::cli::types::{Cli, Commands};
use virtues::VirtuesBuilder;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Inside a sandboxed unit, before any startup: there is no box
    // environment to read and no service user to become.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("sandbox-bridge") {
        std::process::exit(virtues::sandbox::bridge::main(&args[2..]));
    }
    // Development only: drive the server's browser once, with no server.
    #[cfg(debug_assertions)]
    if args.get(1).map(String::as_str) == Some("browser-check") {
        let url = args.get(2).cloned().unwrap_or_else(|| "https://example.com/".into());
        std::process::exit(virtues::chromium::dev_check(&url).await);
    }

    // Trivial subcommands (--version, --help) skip the heavy startup path:
    // no tracing init, no observability, no .env loading, no rustls provider.
    // Without this, `virtues --version` prints two lines of OTel/observability
    // noise before the version itself — visibly broken when install.sh's
    // post-install health check captures the output. Detect on raw argv so
    // we don't pay clap's parse cost either.
    //
    // Anything matching is handled by clap below as normal; we just skip the
    // setup that wouldn't have produced useful output for a one-shot probe.
    let is_trivial = std::env::args()
        .nth(1)
        .map(|a| matches!(a.as_str(), "--version" | "-V" | "--help" | "-h"))
        .unwrap_or(false);

    if !is_trivial {
        // Install the ring CryptoProvider as the process-wide default.
        // We use rustls with `default-features = false, features = ["ring"]` to
        // avoid aws-lc-rs (and aws-lc-sys, which doesn't cross-compile under
        // GCC 11). Rustls 0.23 requires the provider to be installed once at
        // startup before any TLS work — the box serves no TLS itself, but
        // outbound HTTPS to atlas (via reqwest with rustls-tls-webpki-roots)
        // still needs the provider installed.
        //
        // ring plus the hybrid post-quantum group (virtues_iroh::pqkx), so
        // every outbound connection offers X25519MLKEM768 first. That covers
        // chat turns leaving for the gateway and providers, which would
        // otherwise be recordable now and readable once X25519 falls. Hosts
        // without it answer with X25519 in the same handshake.
        virtues_iroh::pqkx::provider()
            .install_default()
            .expect("install rustls CryptoProvider");

        // Load env in this priority order:
        //   1. Existing process env (set by systemd's EnvironmentFile or the
        //      operator's `env VAR=… virtues …` invocation) — never override.
        //   2. The box env file the installer wrote, wherever the install put
        //      its data dir (`box_env::path_for_startup`). Lets
        //      `sudo -u virtues virtues init` work without exporting it first.
        //   3. .env in the working folder or one above it (Mac/dev convention).
        //   4. ../.env (for running from virtues-core/ during dev).
        //
        // The box env file belongs to the service user. Root must not let it
        // say where the install or its state is, or the service user could
        // point root's `uninstall`, `restore` or `update` at paths it picked
        // (`virtues::box_env::ROOT_IGNORES`). On a Mac, root also takes only
        // Virtues' own settings from it (`virtues::box_env::root_takes`). On
        // Linux the service user has sudo, so the file could give it nothing
        // more, and a box behind a proxy sets `HTTPS_PROXY` there for root's
        // `virtues update`.
        let set_before: Vec<bool> =
            virtues::box_env::ROOT_IGNORES.iter().map(|k| std::env::var_os(k).is_some()).collect();
        #[cfg(unix)]
        let is_root = unsafe { libc::geteuid() } == 0;
        #[cfg(not(unix))]
        let is_root = false;
        let box_env = virtues::box_env::path_for_startup();
        if is_root && cfg!(target_os = "macos") {
            virtues::box_env::load_for_root(&box_env);
        } else {
            let _ = dotenv::from_path(&box_env);
        }
        // Root on a Mac stops there. `dotenv()` looks in the working folder
        // and every folder above it, and `sudo virtues` can be run from a
        // folder another account writes in.
        if !(is_root && cfg!(target_os = "macos")) && dotenv::dotenv().is_err() {
            let _ = dotenv::from_path("../.env");
        }
        if is_root {
            for (key, was_set) in virtues::box_env::ROOT_IGNORES.iter().zip(set_before) {
                if !was_set {
                    std::env::remove_var(key);
                }
            }
            // The state locations come from install.json, never the env file
            // (`cli::storage::settle_for_root`).
            let cmd = std::env::args().nth(1).unwrap_or_default();
            if let Err(why) = virtues::cli::storage::settle_for_root(&cmd) {
                eprintln!("error: {why}");
                std::process::exit(1);
            }
        }

        // On a box install, DB-touching CLI commands must run as the `virtues`
        // service user (Unix-socket peer auth maps OS user → Postgres role).
        // Running `virtues init` as adam/root used to burn a fake 30s
        // "Postgres did not accept connections" timeout. Self-correct instead.
        #[cfg(unix)]
        maybe_reexec_as_service_user();

        // Initialize tracing.
        //
        // Interactive subcommands share stdout with cliclack/dialoguer wizards
        // — INFO log lines collide with the TUI and break the carefully drawn
        // rail-connected prompts. So:
        //   • Default to `warn` for interactive subcommands; full `info` for
        //     `server` and the background/daemon commands.
        //   • Always write tracing output to stderr so cliclack owns stdout
        //     cleanly, even when RUST_LOG bumps the filter to debug.
        // RUST_LOG still overrides for debugging.
        let interactive = matches!(
            std::env::args().nth(1).as_deref(),
            Some("init")
                | Some("pair")
                | Some("link")
                | Some("login")
                | Some("subscribe")
                | Some("status")
                | Some("doctor")
                | Some("update")
                | Some("upgrade")
                | Some("backup")
                | Some("restore")
                | Some("reset")
                | Some("configure-inference")
                | Some("reindex")
                | Some("export")
                | Some("warm-models")
        );
        let data_verb = std::env::args()
            .nth(1)
            .is_some_and(|cmd| virtues::cli::types::DATA_VERBS.contains(&cmd.as_str()));
        // The format (text on a terminal, JSON under systemd) and the field
        // vocabulary live in `observe`; the noise floor is this binary's own
        // judgment, so it stays here.
        virtues::observe::init(if data_verb {
            "error"
        } else if interactive {
            "warn"
        } else {
            "info"
        });

        // No metrics exporter, and no continuous telemetry egress: the
        // running box reports nothing anywhere. All of it is box-local (see
        // api/system_telemetry.rs + the app_ai_calls / app_system_samples
        // tables). The old OpenTelemetry OTLP exporter was removed: it was
        // egress and dropped-on-restart.
        //
        // The ONE exception, and this comment used to deny it outright: when
        // the daemon dies abnormally, systemd's `ExecStopPost` runs
        // `virtues report-crash`, which posts the exit status and a 50-line
        // journal tail to atlas. It is on by default and `VIRTUES_DIAG=off`
        // disables it (cli/diag.rs, documented in docs/operate/recovery.md,
        // reported by `virtues doctor` and `virtues status --json`). A crash
        // is recorded in this box's own journal either way.
    }

    // Inject the rich version (semver + codename + date + sha) into clap's
    // `--version`/`-V`. The derive uses CARGO_PKG_VERSION; override it at the
    // parse site since the codename is computed from the baked git sha.
    let cli = {
        use clap::{CommandFactory, FromArgMatches};
        // clap wants a &'static str; the version is fixed for the process, so
        // leak the one-time String.
        let version: &'static str =
            Box::leak(virtues::codename::long_version().into_boxed_str());
        let matches = Cli::command().version(version).get_matches();
        match Cli::from_arg_matches(&matches) {
            Ok(c) => c,
            Err(e) => e.exit(),
        }
    };

    // Handle Doctor early (no app stack — the report opens its own DB pool
    // best-effort, and an unreadable DB is itself a finding, not a crash).
    if matches!(cli.command, Some(Commands::Doctor)) {
        std::process::exit(virtues::cli::doctor::run().await);
    }

    // Handle WarmModels early (no database needed — just downloads ML models)
    if matches!(cli.command, Some(Commands::WarmModels)) {
        use virtues::cli::ui;
        // Show what will be exercised (accelerator, precision, on-disk state)
        // before pulling anything — the same ledger `virtues doctor` prints.
        // A missing GGUF is a hard stop here: warming would fail against it
        // anyway, so fail with the remedy instead of a sidecar error.
        let mut issues = ui::Issues::new();
        ui::section("Warm models");
        virtues::cli::doctor::print_inference(
            &virtues::inference_report::resolution_report(),
            &mut issues,
        );
        if issues.has_errors() {
            std::process::exit(issues.verdict());
        }
        println!();

        let embedder = virtues::search::get_embedder().await?;
        // Actually embed once, don't just connect: this runs the sidecar's
        // native-dim validation, so a wrong GGUF (e.g. a 1024-dim model where the
        // index holds 768) fails HERE instead of "passing" a connect-only
        // check and silently corrupting the index.
        let probe = embedder.embed_query_async("virtues warm-up probe").await?;
        ui::ok(&format!(
            "embedder ready (stored dim={}, native validated)",
            probe.len()
        ));

        println!();

        return Ok(());
    }

    // Handle Init command early (doesn't need Virtues client).
    //
    // `virtues init` is PLUMBING, not a wizard (agents/build/onboarding.md): resolve
    // config from the env the installer wrote, run migrations, mint a pair
    // token, print the handoff. The account/subscribe conversation lives in
    // the web setup wizard (/onboarding) — a TTY is the worst possible medium for
    // billing and OAuth, so the interactive middle this command used to have
    // is gone. The installer execs this at the end of `curl virtues.com/sh`;
    // re-running it by hand is always safe (everything here is idempotent).
    //
    // Power users keep `virtues subscribe` / `account-login` / `migrate` as
    // hidden standalone commands.
    if matches!(cli.command, Some(Commands::Init)) {
        // recommended_config() reads DATABASE_URL, VIRTUES_ENCRYPTION_KEY,
        // STATIC_DIR, STORAGE_PATH, etc. from the process env (systemd
        // EnvironmentFile + dotenv both populate them). Operators who need
        // to override can edit /var/lib/virtues/virtues.env first; there is
        // deliberately no second wizard here — the Recommended/Advanced
        // choice lives one level up, in the installer.
        let config = virtues::setup::recommended_config()?;

        let db = virtues::database::Database::new(&config.database_url)?;
        db.initialize().await?;
        // Match the installer's step iconography (it just printed its own
        // "✓" steps right above us via `ui::ok`), so the handoff reads as one
        // continuous checklist rather than switching to emoji mid-stream.
        println!();
        println!("  {}  {}", console::style("✓").green(), "Database ready");

        // Print the handoff pair code. On a fresh box (install time) this is the
        // standing setup code; if the box is already claimed it is a one-time
        // code — see `api::pair::cli_pair_code`.
        match virtues::api::pair::cli_pair_code(db.pool()).await {
            Ok(minted) => print_link_output(&minted, virtues::api::pair::server_id(db.pool()).await.as_deref()),
            Err(e) => {
                println!();
                println!("  ⚠  could not produce a pair code: {e}");
                println!("     Run `virtues pair` later to get one.");
            }
        }

        return Ok(());
    }

    // ─── `virtues pair` (aliases: `login`, `link`) ──────────────────────────
    // THE human verb for connecting a device to the box (agents/build/onboarding.md). Mints a
    // CLI-origin pair token (authorized immediately because typing this
    // command IS proof of physical access), prints the six-digit code and
    // the server's addresses, then waits until a device pairs. The wait is
    // also the client-isolation detector: a code nobody manages to use is the
    // only box-side signal for a network that blocks device-to-device traffic.
    if let Some(Commands::Pair { no_wait, json }) = &cli.command {
        let database_url = virtues::database::normalize_database_url()?;
        let db = virtues::database::Database::new(&database_url)?;
        // On an UNCLAIMED box this shows the standing setup code (it rotates,
        // and is replaced after use). On a CLAIMED box it mints a FRESH
        // ONE-TIME code, consumed on use — the always-live standing code is
        // retired at claim. See `api::pair::cli_pair_code`.
        match virtues::api::pair::cli_pair_code(db.pool()).await {
            Ok(minted) if *json => {
                // Exactly one object on stdout; everything else goes to stderr.
                let server_id = virtues::api::pair::server_id(db.pool()).await;
                println!("{}", virtues::cli::link::pair_json(&minted, server_id.as_deref()));
                return Ok(());
            }
            Ok(minted) => {
                print_link_output(&minted, virtues::api::pair::server_id(db.pool()).await.as_deref());
                if !*no_wait {
                    use virtues::cli::link::wait_for_new_device;
                    println!("  Waiting for a device to connect… (Ctrl+C to exit)");
                    match wait_for_new_device(db.pool()).await {
                        Ok(()) => {
                            println!();
                            println!("  ✓ Connected. Finish setup in the app.");
                        }
                        Err(e) => eprintln!("  (stopped waiting: {e})"),
                    }
                }
                return Ok(());
            }
            Err(e) => {
                eprintln!("error: could not produce a pair code: {e}");
                eprintln!("hint: is the database reachable? DATABASE_URL={}", database_url);
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues device <ls|rm|add>` ───────────────────────────────────────
    // The allowlist as a CLI — "who can reach this box?" is one list. `ls`
    // shows non-revoked devices, `rm` de-allowlists one (next dial refused at
    // the handshake), `add` prints the standing pair code (same as `pair`).
    // Bare-pool: the on-box operator is the owner (physical access = you).
    if let Some(Commands::Device { action }) = &cli.command {
        use virtues::cli::types::DeviceCommands;
        let database_url = virtues::database::normalize_database_url()?;
        let db = virtues::database::Database::new(&database_url)?;
        let pool = db.pool();
        match action {
            DeviceCommands::Ls => {
                use virtues::cli::ui;
                let devices = virtues::api::devices::list_devices_cli(pool).await?;
                if devices.is_empty() {
                    println!();
                    ui::skip("no devices on the allowlist — run `virtues device add` to pair one");
                    println!();
                    return Ok(());
                }
                println!();
                println!(
                    "  {}",
                    console::style(format!(
                        "{:<30}  {:<12}  {:<22}  {:<14}  {:<14}  {}",
                        "ID", "KIND", "LABEL", "KEY", "VERSION", "LAST SEEN"
                    ))
                    .dim()
                );
                for (id, kind, label, endpoint_id, last_seen, version) in &devices {
                    let key = endpoint_id
                        .as_deref()
                        .map(|n| ui::ellipsize_middle(n, 14))
                        .unwrap_or_else(|| "—".to_string());
                    // Relative on a TTY (a ledger you scan); absolute RFC 3339
                    // when piped (a log you correlate).
                    let seen = match last_seen {
                        Some(t) if ui::tty() => ui::rel_time(*t),
                        Some(t) => t.to_rfc3339(),
                        None => "never".to_string(),
                    };
                    let label = if label.chars().count() > 22 {
                        format!("{}…", label.chars().take(21).collect::<String>())
                    } else {
                        label.clone()
                    };
                    let version = version.as_deref().unwrap_or("—");
                    println!("  {id:<30}  {kind:<12}  {label:<22}  {key:<14}  {version:<14}  {seen}");
                }
                println!();
                return Ok(());
            }
            DeviceCommands::Rm { id } => match virtues::api::devices::revoke_device_cli(pool, id).await {
                Ok(true) => {
                    virtues::cli::ui::ok(&format!(
                        "revoked {id}. Your server refuses its requests from now on and drops its key at its next allowlist check."
                    ));
                    return Ok(());
                }
                Ok(false) => {
                    eprintln!("error: no active device with id {id} (already revoked or unknown)");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!("error: revoke failed: {e}");
                    std::process::exit(1);
                }
            },
            DeviceCommands::Add => match virtues::api::pair::cli_pair_code(pool).await {
                Ok(minted) => {
                    print_link_output(&minted, virtues::api::pair::server_id(pool).await.as_deref());
                    return Ok(());
                }
                Err(e) => {
                    eprintln!("error: could not produce a pair code: {e}");
                    std::process::exit(1);
                }
            },
        }
    }

    // ─── `virtues report-crash` ─────────────────────────────────────────────
    // systemd post-stop hook. ALWAYS exits 0 — a failed diag post must
    // never cascade into a "post-stop hook failed" event. Handled here
    // (not in `cli::run`) so we don't depend on a healthy DB pool; the
    // crash may BE the DB pool going down.
    if matches!(cli.command, Some(Commands::ReportCrash)) {
        let _ = virtues::cli::report_crash::run().await;
        return Ok(());
    }

    // ─── `virtues backup` ───────────────────────────────────────────────────
    // Produces a single tarball of the full box state (DB + lake + env +
    // manifest). Detailed in `virtues::cli::backup`. Runs against a bare DB
    // pool — does not need the full app stack.
    if let Some(Commands::Backup {
        output,
        force,
        allow_missing_key,
        verify,
        key_file,
        volume,
        init_key,
        rotate_key,
    }) = &cli.command
    {
        if *init_key || *rotate_key {
            let minted = if *rotate_key {
                virtues::cli::backup::rotate_key()
            } else {
                virtues::cli::backup::init_key()
            };
            match minted {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        // Verification needs no database at all — it reads one file.
        if let Some(archive) = verify {
            match virtues::cli::restore::verify(archive.clone(), key_file.clone()).await {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("error: verification failed: {e}");
                    std::process::exit(1);
                }
            }
        }
        let database_url = virtues::database::normalize_database_url()?;
        let db = virtues::database::Database::new(&database_url)?;
        let result = match volume {
            Some(target) => {
                virtues::cli::backup_volume::run_cli(db.pool().clone(), target, *allow_missing_key).await
            }
            None => virtues::cli::backup::run(
                db.pool(),
                output.clone(),
                *force,
                *allow_missing_key,
            )
            .await
            .map(|_| ()),
        };
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: backup failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues restore` ──────────────────────────────────────────────────
    // Destructive. Refuses if the service is running (unless --force), if
    // the manifest's schema is newer than this binary's, or if any sha256
    // doesn't match. Detailed in `virtues::cli::restore`.
    if let Some(Commands::Restore {
        path,
        force,
        from_volume,
        key_file,
    }) = &cli.command
    {
        match virtues::cli::restore::run(
            path.clone(),
            *force,
            from_volume.clone(),
            key_file.clone(),
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: restore failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues uninstall` ────────────────────────────────────────────────
    // Destructive, root-gated, typed-hostname confirm. Handled here (not in
    // `cli::run`) because it must not require a healthy DB pool — uninstall
    // is exactly what you reach for when the install is broken.
    if let Some(Commands::Postgres { cmd }) = &cli.command {
        use virtues::cli::types::PostgresCmd;
        let PostgresCmd::MoveToBundled { undo } = cmd;
        let result = if *undo {
            virtues::cli::postgres_move::undo().await
        } else {
            virtues::cli::postgres_move::move_to_bundled().await
        };
        if let Err(e) = result {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    if let Some(Commands::Storage { cmd }) = &cli.command {
        use virtues::cli::types::StorageCmd;
        match cmd {
            StorageCmd::Show => virtues::cli::storage::show(),
            StorageCmd::SetPath { key, path } => {
                if let Err(e) = virtues::cli::storage::set_path(key, path) {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        return Ok(());
    }

    if let Some(Commands::Uninstall { keep_data, purge_models, force }) = &cli.command {
        match virtues::cli::uninstall::run(*keep_data, *purge_models, *force).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: uninstall failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues reset` (HIDDEN, testing) ──────────────────────────────────
    // Destructive: wipes the box (DB + lake) back to fresh state. Handled here
    // (not in `cli::run`) because it manages the schema itself and runs against
    // a bare pool, like restore/uninstall.
    if let Some(Commands::Reset { keep_data, yes, force }) = &cli.command {
        match virtues::cli::reset::run(*keep_data, *yes, *force).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: reset failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues configure-inference` ──────────────────────────────────────
    // Recover after a manual endpoint's model changed. Runs BEFORE the app
    // builds the guarded embedder — which would itself fail on the very
    // fingerprint mismatch this command exists to fix.
    if let Some(Commands::ConfigureInference {
        embed_url,
        embed_model,
        reembed,
        yes,
        recommended,
    }) = &cli.command
    {
        let result = match embed_url {
            _ if *recommended => virtues::cli::model_set::use_recommended().await,
            Some(url) => {
                virtues::cli::configure_inference::switch(
                    url,
                    embed_model.as_deref(),
                    *reembed || *yes,
                )
                .await
            }
            None => virtues::cli::configure_inference::run(*reembed, *yes).await,
        };
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: configure-inference failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues reindex` ──────────────────────────────────────────────────
    // Rebuild the derived search index from source. Runs BEFORE normal init:
    // its ensure_embedding_dims refuses the width change (e.g. halfvec 256→384)
    // while the index is populated — reindex is the wedge-clearer.
    if let Some(Commands::Reindex { yes }) = &cli.command {
        match virtues::cli::reindex::run(*yes).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: reindex failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues lake-adopt` ───────────────────────────────────────────────
    // Pull the recordings that predate the lake into it. Needs only a pool (and
    // STORAGE_PATH from the box env), so it runs here rather than paying for the
    // whole client stack.
    // `virtues export` needs only a pool and the lake.
    if let Some(Commands::Export { folder, skip_files }) = &cli.command {
        let folder = folder.clone().unwrap_or_else(virtues::cli::export::default_folder);
        match virtues::cli::export::run(&folder, *skip_files).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: export failed: {e}");
                std::process::exit(1);
            }
        }
    }

    if let Some(Commands::LakeAdopt { dry_run }) = &cli.command {
        match virtues::cli::lake_adopt::run(*dry_run).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: lake-adopt failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues update` ───────────────────────────────────────────────────
    // Self-update from the latest GitHub Release (or a pinned --version
    // tag). Stops the service, swaps the binary, applies migrations,
    // restarts. Detailed in `virtues::cli::update`.
    if let Some(Commands::Update { check, version, pre, force, only }) = &cli.command {
        match virtues::cli::update::run(*check, version.clone(), *pre, *force, only.clone()).await
        {
            Ok(()) => return Ok(()),
            Err(e) => {
                if !*check {
                    virtues::cli::auto_update::record_update_failure(&e);
                }
                eprintln!("error: update failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues channel` ──────────────────────────────────────────────────
    // Read or write the followed release channel. Sits with update/rollback
    // above the DB setup because it must work on a box whose database is
    // unhealthy — the channel file is in the state root precisely so that
    // updating a broken box doesn't depend on the broken part.
    if let Some(Commands::Channel { channel }) = &cli.command {
        use virtues::cli::channel::{self, Channel};
        match channel {
            None => {
                println!("{}", channel::current());
                return Ok(());
            }
            Some(raw) => match Channel::parse(raw) {
                Some(c) => match channel::set(c) {
                    Ok(()) => {
                        virtues::cli::ui::ok(&format!("following the {c} channel"));
                        if c == Channel::Prerelease {
                            virtues::cli::ui::skip(
                                "`virtues update` now takes prereleases without --pre",
                            );
                        } else {
                            // Going back to stable does not roll anything back;
                            // say so here rather than letting it look like the
                            // next update silently did nothing.
                            virtues::cli::ui::skip(
                                "a box ahead of stable stays put until stable catches up",
                            );
                        }
                        return Ok(());
                    }
                    Err(e) => {
                        eprintln!("error: could not set channel: {e}");
                        std::process::exit(1);
                    }
                },
                None => {
                    eprintln!("error: unknown channel {raw:?} — expected 'stable' or 'prerelease'");
                    std::process::exit(1);
                }
            },
        }
    }

    // ─── `virtues rollback` ─────────────────────────────────────────────────
    // Flip `current` back to the previous release slot and restart — the
    // atomic inverse of an update's activation. Like Update, needs no DB.
    if let Some(Commands::Rollback) = &cli.command {
        match virtues::cli::update::rollback().await {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: rollback failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues prepare` ──────────────────────────────────────────────────
    // Fetch + stage + preflight the next release WITHOUT installing it. Needs
    // no DB (and must run without one — a box whose database is unhealthy is a
    // box that wants the next release ready to go).
    if let Some(Commands::Prepare { force }) = &cli.command {
        match virtues::cli::update::prepare(*force).await {
            Ok(virtues::cli::update::Prepared::UpToDate) => {
                virtues::cli::ui::ok("already on the newest build for this channel");
                return Ok(());
            }
            Ok(virtues::cli::update::Prepared::Already { slot_id }) => {
                virtues::cli::ui::ok(&format!(
                    "{slot_id} is already staged — `virtues activate` installs it"
                ));
                return Ok(());
            }
            Ok(virtues::cli::update::Prepared::Staged { slot_id }) => {
                virtues::cli::ui::ok(&format!(
                    "{slot_id} staged — `virtues activate` installs it"
                ));
                return Ok(());
            }
            Err(e) => {
                eprintln!("error: prepare failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues activate` ─────────────────────────────────────────────────
    // Install what `prepare` staged, and record how it went where Settings
    // reads it. Like Update, deliberately does NOT touch the DB here; the new
    // binary's `migrate` does that after the flip.
    if let Some(Commands::Activate) = &cli.command {
        match virtues::cli::auto_update::activate_recorded().await {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: activate failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues auto-update` ──────────────────────────────────────────────
    // The nightly pass the server fires: prepare, then activate. Root, no DB.
    if let Some(Commands::AutoUpdate) = &cli.command {
        match virtues::cli::auto_update::run().await {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("error: auto-update failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // ─── `virtues agent-key` / `agent-exec` / `mcp` ─────────────────────────
    // None opens the database. An agent key's file is a file, and the agent
    // user it serves has no database role: its verbs go to the server, and
    // `mcp` only relays to it.
    if matches!(cli.command, Some(Commands::AgentKey { .. } | Commands::AgentExec { .. } | Commands::Mcp)) {
        let outcome = match cli.command {
            Some(Commands::AgentKey { cmd }) => virtues::cli::agent_key::manage(cmd).await,
            Some(Commands::AgentExec { key }) => virtues::cli::agent_key::exec(key).await,
            Some(Commands::Mcp) => virtues::cli::mcp::serve(None).await,
            _ => unreachable!(),
        };
        if let Err(e) = outcome {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // DATABASE_URL (Postgres) must be set — no default. Fail loudly if missing.
    // It's already in the process env, so subprocess actions inherit it as-is.
    let database_url = virtues::database::normalize_database_url()?;

    // Initialize Virtues client. The lake location resolves inside the builder,
    // via `storage::lake::lake_root`. Reading STORAGE_PATH here as well would be
    // a second expression of the same rule — exactly the divergence that
    // resolver exists to prevent.
    let virtues = VirtuesBuilder::new().database(&database_url).build().await?;

    // The server checks once that its key opens the secrets it sealed, in
    // the background so a slow database never holds up the start. It only
    // reads, so running beside the migrations is safe. A failure is logged
    // and shown in attention, and never stops the server.
    //
    // Beside it, the server empties revoked sign-ins that an earlier release
    // left holding their tokens. That pass waits for the migrations itself.
    if matches!(cli.command, None | Some(Commands::Server { .. })) {
        let pool = virtues.database.pool().clone();
        tokio::spawn(async move { virtues::secrets::check_key_at_start(&pool).await });
        let database = virtues.database.clone();
        tokio::spawn(async move { virtues::credentials::empty_revoked_at_start(&database).await });
    }

    // Default to the server if no command specified. `Commands::Server` runs
    // the migrations and the seed itself; doing them here as well ran both
    // twice on every start.
    let cli = if cli.command.is_none() {
        // In production (Nomad), NOMAD_PORT_http is set to the dynamically allocated port.
        // Fall back to 8000 for local development.
        let port = env::var("NOMAD_PORT_http")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8000);

        Cli {
            command: Some(Commands::Server {
                // Dual-stack: `[::]` accepts both IPv4 and IPv6 (incl. the WG
                // tunnel's ULA fd00:5654::1 that pairing bundles advertise).
                // `0.0.0.0` would be IPv4-only and unreachable over the tunnel.
                host: "[::]".to_string(),
                port,
            }),
        }
    } else {
        cli
    };

    // Run CLI commands
    virtues::cli::run(cli, virtues).await?;

    Ok(())
}

// NOTE: the first-boot trust pitch (`print_account_intro`) that used to live
// here moved to the web setup wizard's account step — the user now makes the
// account decision in a browser, so that's where the pitch belongs. Its
// design rules travel with it (kept in the wizard's comments): first-person
// claims only, no named-competitor comparisons (Lanham/trade-libel exposure),
// the virtues-api sunset commitment as the closer, and every claim must stay
// true in lockstep with shipped features.

/// The Virtues wordmark — a serif figlet ("Georgia11") that opens the CLI
/// journey. Plain text on purpose: this output is frequently piped, captured,
/// and read over SSH, so no ANSI styling that would garble in a log.
fn print_banner() {
    const WORDMARK: &str = r#"
              ,,
`7MMF'   `7MF'db             mm
  `MA     ,V                 MM
   VM:   ,V `7MM  `7Mb,od8 mmMMmm `7MM  `7MM  .gP"Ya  ,pP"Ybd
    MM.  M'   MM    MM' "'   MM     MM    MM ,M'   Yb 8I   `"
    `MM A'    MM    MM       MM     MM    MM 8M"""""" `YMMMa.
     :MM;     MM    MM       MM     MM    MM YM.    , L.   I8
      VF    .JMML..JMML.     `Mbmo  `Mbod"YML.`Mbmmd' M9mmmP'
"#;
    println!("{WORDMARK}");
    println!("   This is technology that helps you be the person you ought to become.");
    println!();
}

/// Print the boxed "Your server is ready" call-to-action — the one thing the
/// user must act on, so it's the only block with a border. The pair code is the
/// single most important glyph on screen: bright + bold on a TTY, plain when
/// piped/captured. The box itself uses Unicode line-drawing (renders fine in
/// terminals and logs); only the colour is TTY-gated to avoid garbling logs.
fn print_pair_hero(display: &str, minutes_left: i64) {
    use console::style;
    const W: usize = 54; // inner width between the borders (fits the downloads URL line)
    let tty = console::Term::stdout().is_term();

    let top = format!("  ┌{}┐", "─".repeat(W));
    let bot = format!("  └{}┘", "─".repeat(W));
    let blank = format!("  │{}│", " ".repeat(W));
    // A left-padded content line, right-padded to the inner width.
    let line = |content: &str| {
        let pad = W.saturating_sub(content.chars().count());
        format!("  │{}{}│", content, " ".repeat(pad))
    };

    println!("{top}");
    println!("{blank}");
    println!("{}", line("   Your server is ready."));
    println!("{blank}");
    println!("{}", line("   1.  Get the app     https://virtues.com/downloads"));

    // The code line: pad on the *visible* length (ANSI is zero-width), then
    // wrap just the code in colour so the right border still aligns.
    let prefix = "   2.  Enter code      ";
    let pad = W.saturating_sub(prefix.chars().count() + display.chars().count());
    let code = if tty {
        style(display).cyan().bold().to_string()
    } else {
        display.to_string()
    };
    println!("  │{prefix}{code}{}│", " ".repeat(pad));

    println!("{blank}");
    // The code expires on its own clock, and this text stays on screen after
    // `init` exits, so say how long it lasts rather than "while shown".
    let unit = if minutes_left == 1 { "minute" } else { "minutes" };
    println!("{}", line(&format!("   Works for about {minutes_left} {unit}.")));
    println!("{}", line("   For a new code, run:  virtues pair"));
    println!("{blank}");
    println!("{bot}");
}

/// `server_id` is this server's id (`api::pair::server_id`): the QR carries
/// it so the app can refuse any other server, and its fingerprint is printed
/// for someone who types the code. `None` before the server has first
/// started, and then the QR is the plain line.
fn print_link_output(minted: &virtues::api::pair::MintedToken, server_id: Option<&str>) {
    use virtues::cli::link::{reachable_box_origins, ssh_context, ssh_forward_host, ssh_handoff_block, THIS_MACHINE};
    let is_dev = std::env::var("ENVIRONMENT").map(|v| v == "dev").unwrap_or(false);
    let web_port = std::env::var("VIRTUES_WEB_PORT").unwrap_or_else(|_| "5173".to_string());
    let token = &minted.token;
    let display = minted.display_code();

    println!();

    if is_dev {
        println!("─────────────────────────────────────────────────────────");
        println!("  [dev] http://localhost:{web_port}/pair#t={token}");
        println!("─────────────────────────────────────────────────────────");
        return;
    }

    // Skip the wordmark when the installer chained straight into `init` — it
    // already printed the serif banner at the top of `curl … | sh`. Standalone
    // `virtues pair` / `virtues init` runs still get it.
    if std::env::var_os("VIRTUES_NO_BANNER").is_none() {
        print_banner();
    }
    // Round up, so a code minted a few seconds ago still reads as its full window.
    let seconds_left = (minted.expires_at - chrono::Utc::now()).num_seconds().max(0);
    let minutes_left = ((seconds_left + 59) / 60).max(1);
    print_pair_hero(&display, minutes_left);

    // A QR of one "address   code" line, the shape printed below for
    // pasting, so the iPhone app pairs from it as from a paste. The raw LAN
    // address, because a phone camera can't be assumed to resolve `.local`.
    //
    // The address carries this server's id as its user part
    // (`http://<id>@192.168.1.20:8000`), and the app refuses a server that
    // answers with any other id (`virtues_reach_client::pair`). The user
    // part is where an app from before the pin can carry it without harm: it
    // reads the line the same way, and the request it sends works as before.
    // The QR holds the short-lived code and the id, which is public. No key.
    let qr_line = virtues::cli::link::qr_pair_line(
        server_id,
        &virtues::cli::link::forward_host(),
        virtues::cli::link::INTERNAL_PORT,
        &display,
    );
    println!();
    println!("  On an iPhone, scan this with the Virtues app:");
    println!();
    virtues::cli::commands::deploy::print_qr_block(&qr_line);
    if let Some(fingerprint) = server_id.and_then(virtues_reach_client::pair::server_fingerprint) {
        println!();
        println!("  Server fingerprint:  {fingerprint}");
        println!("    If you type the code, the app shows a fingerprint after it pairs.");
        println!("    Check that it matches this one.");
    }

    // On SSH: the desktop app needs a route to the box. On isolated networks
    // (office/hotel) mDNS is blocked, so the existing SSH session is the
    // reliable path — print the forward recipe ("auto-notice everything").
    if let Some(ssh) = ssh_context() {
        println!();
        let host = ssh_forward_host();
        for line in ssh_handoff_block(&ssh, &host) {
            println!("{line}");
        }
    }

    // WHERE TO GET THE APP — not a browser URL to pair in.
    //
    // This block used to read "No app yet? Open in a browser on your network:"
    // followed by the box's `/pair#t=…` URLs. Those URLs resolve to a page
    // whose entire job is to say you are on the wrong surface: an allowlisted
    // iroh key is the credential, a browser tab holds none, and
    // `/api/pair/consume` rejects `kind: "browser"` outright. So the one line
    // offered to someone who does NOT have the app sent them to a dead end,
    // and it was the last thing the DIY installer printed.
    //
    // The honest fallback for "no app yet" is where to get one.
    println!();
    println!("  Don't have the app yet?  https://virtues.com/downloads");
    println!("    Enter the code above in it. A browser can't pair, because");
    println!("    pairing needs a key that only the app holds.");

    // The server's addresses, for the app's "Enter address and code" form when
    // its network search comes up empty: an isolated office LAN, a server on
    // another subnet, a VM behind shared networking. Each line carries the
    // code too, so copying one line fills both fields of that form.
    //
    // The loopback line works only in an app on this same machine, so it is
    // printed apart, under a line that says so.
    let urls = reachable_box_origins(is_dev, &web_port);
    let (here, elsewhere): (Vec<_>, Vec<_>) = urls.iter().partition(|u| u.label == THIS_MACHINE);
    // Each line carries this server's id, so the app can pair through the
    // relay when a firewall or the network stops it reaching the address
    // (`cli::link::pair_line`). A typed code can't, because it has no id.
    use virtues::cli::link::pair_line;
    if !elsewhere.is_empty() {
        println!();
        println!("  If the app can't find this server, paste one of these lines into it.");
        println!("  A pasted line works through a firewall and on networks that keep");
        println!("  devices apart:");
        for url in &elsewhere {
            println!("    {}", pair_line(server_id, &url.url, &display));
        }
        if let Some(v6) = virtues::net_check::compute_net_status().ipv6_global {
            println!("    {}", pair_line(server_id, &format!("http://[{v6}]:8000"), &display));
        }
    }
    if !here.is_empty() {
        println!();
        println!("  Only in the Virtues app on this same computer:");
        for url in &here {
            println!("    {}", pair_line(server_id, &url.url, &display));
        }
    }

    println!("─────────────────────────────────────────────────────────");
}

/// Re-exec `sudo -u <service user> <argv>` when a DB-touching CLI command runs
/// as the wrong OS user on a box install. The service user is the install
/// manifest's (`install_manifest::service_user`), `virtues` on a Linux box.
///
/// Box installs talk to Postgres over the Unix socket with peer auth, so the
/// OS user IS the database identity: only the service user (and the systemd
/// unit, which runs as it) can connect. A human SSH'd in as their own login (or
/// root) typing `virtues init` would get an instant-but-permanent auth error.
/// Rather than telling them to retype the command, become the right user.
///
/// Guards (all must hold, so dev machines are never touched):
///   - argv[1] is one of the DB-touching interactive commands
///   - the box env file exists where the installer put it
///     (`box_env::installed_path`, the box-install marker)
///   - the current user isn't already the service user
///
/// On exec failure (no sudo rights, etc.) we print the one-line manual hint
/// and exit — never fall through to the misleading Postgres timeout.
#[cfg(unix)]
fn maybe_reexec_as_service_user() {
    // Who each command runs as: `cli::types::RUNS_AS_SERVICE_USER`, which
    // says why.
    let Some(cmd) = std::env::args().nth(1) else { return };
    if !virtues::cli::types::RUNS_AS_SERVICE_USER.contains(&cmd.as_str()) {
        return;
    }
    // `configure-inference --recommended` writes and starts a systemd unit and
    // opens no database, so it keeps root (`cli::model_set::use_recommended`).
    if cmd == "configure-inference" && std::env::args().any(|a| a == "--recommended") {
        return;
    }
    if !virtues::box_env::installed_path().exists() {
        return;
    }
    let service_user = virtues::install_manifest::service_user();
    let user = std::process::Command::new("id")
        .arg("-un")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    if user.is_empty() || user == service_user {
        return;
    }
    // The one root moment the NEW binary gets during an update, and the last
    // instruction before it is given away: the orchestrator (the OLD binary)
    // spawns `virtues migrate` as root, and this guard is about to demote it
    // to `virtues` — which can never chown root-owned state back to itself.
    // System repairs run HERE, before the drop. Putting them after the demotion
    // (in the Migrate arm of cli/mod.rs, where they also sit) is exactly the
    // mistake that shipped in v0.1.5-staging.72: the repair was present,
    // root-gated, and skipped silently on every box because this re-exec had
    // already stripped root by the time it ran. run() gates on euid 0 itself,
    // so a non-root login user passing through this demotion skips repairs
    // rather than half-running them.
    //
    // A refusal (the release this binary is in can't run as staged) exits
    // non-zero here, before any migration: the old orchestrator then refuses
    // the release under `migrate --check` or flips back under `migrate`.
    if cmd == "migrate" {
        if let Err(why) = virtues::cli::system_repairs::run() {
            eprintln!("{why}");
            std::process::exit(1);
        }
    }
    eprintln!("(running as '{user}', switching to the '{service_user}' service user)");
    use std::os::unix::process::CommandExt;
    let mut reexec = std::process::Command::new("sudo");
    reexec.arg("-u").arg(service_user);
    // `SSH_CONNECTION` is set in this (login-user) process but stripped by
    // sudo's env_reset. It carries the box-side IP the client reached us on —
    // the only provably-reachable address for the SSH-forward handoff (the LAN
    // IP is unreachable on client-isolated wifi). Thread it across via an `env`
    // prefix (run as the virtues user, after the privilege drop), which
    // sidesteps any sudoers env policy. Absent over a console login → omitted,
    // and the handoff falls back to the overlay/LAN address.
    if let Some(ip) = std::env::var("SSH_CONNECTION")
        .ok()
        .and_then(|c| c.split_whitespace().nth(2).map(str::to_string))
        .filter(|s| !s.is_empty())
    {
        reexec.arg("env").arg(format!("VIRTUES_SSH_SERVER_IP={ip}"));
    }
    // This binary by its full path, then the arguments after argv[0]: sudo
    // searches only its `secure_path`, which leaves out /usr/local/bin on
    // RHEL, Rocky and Alma, so a bare `virtues` would not be found.
    let mut args = std::env::args();
    let argv0 = args.next().unwrap_or_else(|| "virtues".to_string());
    let program = std::env::current_exe().map_or_else(|_| std::path::PathBuf::from(argv0), |p| p);
    let err = reexec.arg(program).args(args).exec();
    eprintln!("could not switch user: {err}");
    eprintln!("hint: run it as the service user yourself: sudo -u {service_user} /usr/local/bin/virtues {cmd}");
    std::process::exit(1);
}

// NOTE: the doctor report (inference + reach ledgers + verdict) lives in
// `virtues::cli::doctor`; `virtues warm-models` shares its Inference ledger.
