//! CLI module - command-line interface for Virtues

pub mod auto_update;
pub mod backup;
pub mod channel;
pub mod backup_volume;
pub mod volumes;
pub mod commands;
pub mod agent_key;
pub mod configure_inference;
pub mod data;
pub mod diag;
pub mod doctor;
pub mod export;
pub mod lake_adopt;
pub mod model_set;
pub mod link;
pub mod mcp;
pub mod page_convert;
pub mod reindex;
pub mod report_crash;
pub mod reset;
pub mod restore;
pub mod search_eval;
pub mod session_check;
pub mod slots;
pub mod storage;
pub mod postgres_move;
pub mod system_repairs;
pub mod types;
pub mod ui;
pub mod uninstall;
pub mod upgrade;

use crate::Virtues;
use types::{Cli, Commands};

/// Run the CLI application
pub async fn run(cli: Cli, virtues: Virtues) -> Result<(), Box<dyn std::error::Error>> {
    // Command should always be Some at this point (main.rs handles None case)
    let command = cli.command.expect("Command should be set by main.rs");

    match command {
        Commands::Init => {
            // This command is handled in main.rs before the Virtues client is created
            unreachable!("Init command should be handled in main.rs");
        }

        Commands::Pair { .. } => {
            // Handled in main.rs before the Virtues client is created — it
            // only needs the DB pool, not the full app stack.
            unreachable!("Pair command should be handled in main.rs");
        }

        Commands::Device { .. } => {
            // Same — handled in main.rs against a bare DB pool.
            unreachable!("Device command should be handled in main.rs");
        }

        Commands::Backup { .. } => {
            // Handled in main.rs — runs against a bare DB pool, doesn't
            // need the full Virtues client.
            unreachable!("Backup command should be handled in main.rs");
        }

        Commands::Restore { .. } => {
            // Same.
            unreachable!("Restore command should be handled in main.rs");
        }

        // The data verbs. No `initialize()`: that runs migrations, and a read
        // has no business migrating the database it reads.
        Commands::Query { .. }
        | Commands::Search { .. }
        | Commands::Schema { .. }
        | Commands::Write { .. }
        | Commands::Skill { .. }
        | Commands::Page { .. } => {
            let verbs = data::Verbs::new(virtues.database.pool().clone());
            let outcome = data::run(&verbs, command).await;
            if let Err(e) = outcome {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }

        // `--dry-run` reads the database here, as it stands: no migrations.
        // `--apply` runs in the server; it opens the database this process
        // was pointed at only to name it, and the server must serve that one.
        Commands::Pages { cmd } => {
            virtues.database.connect().await?;
            if let Err(e) = page_convert::run(virtues.database.pool().clone(), cmd).await {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }

        Commands::AgentKey { .. } | Commands::AgentExec { .. } | Commands::Mcp => {
            // Handled in main.rs: none of them opens the database.
            unreachable!("agent-key, agent-exec and mcp are handled in main.rs");
        }

        Commands::Volumes { cmd } => {
            virtues.database.connect().await?;
            let pool = virtues.database.pool();
            match cmd {
                types::VolumesCmd::Ls => volumes::list(&pool).await?,
                types::VolumesCmd::Add { path, name } => {
                    volumes::add(&pool, &path, name).await?
                }
            }
        }

        Commands::Upgrade { .. } => {
            // Same — and intentionally does NOT touch the DB; the new
            // binary's `migrate` does that after the binary swap.
            unreachable!("Upgrade command should be handled in main.rs");
        }

        Commands::Rollback => {
            // Same — a pure slot flip + service restart, no DB.
            unreachable!("Rollback command should be handled in main.rs");
        }

        Commands::Prepare { .. } => {
            // Same — fetches and stages a release without touching the DB or
            // the running install. Must work on a box whose database is down,
            // which is a common reason to want the next release ready.
            unreachable!("Prepare command should be handled in main.rs");
        }

        Commands::Activate => {
            // Same — the staged half of an upgrade; the new binary's `migrate`
            // touches the DB after the flip, not this process.
            unreachable!("Activate command should be handled in main.rs");
        }

        Commands::AutoUpdate => {
            // Same — prepare then activate, both of which avoid the DB.
            unreachable!("AutoUpdate command should be handled in main.rs");
        }

        Commands::Channel { .. } => {
            // Same — reads/writes one file in the state root and must work on a
            // box whose database is down, which is a common reason to be
            // changing channel in the first place.
            unreachable!("Channel command should be handled in main.rs");
        }

        Commands::Postgres { .. } => {
            unreachable!("Postgres command should be handled in main.rs");
        }

        Commands::Storage { .. } => {
            unreachable!("Storage command should be handled in main.rs");
        }

        Commands::Uninstall { .. } => {
            // Same — must work even when the DB pool can't be built;
            // a broken install is uninstall's primary use case.
            unreachable!("Uninstall command should be handled in main.rs");
        }

        Commands::Reset { .. } => {
            // Same — destructive schema management against a bare pool,
            // like Restore/Uninstall.
            unreachable!("Reset command should be handled in main.rs");
        }

        Commands::ConfigureInference { .. } => {
            // Same — must run before the app builds the guarded embedder, which
            // would fail on the fingerprint mismatch this command fixes.
            unreachable!("ConfigureInference command should be handled in main.rs");
        }

        Commands::Reindex { .. } => {
            // Same — runs before the normal init path, whose ensure_embedding_dims
            // would refuse the width change on the still-populated index.
            unreachable!("Reindex command should be handled in main.rs");
        }
        Commands::Export { .. } => {
            // Needs only a pool and the lake, so main.rs runs it first.
            unreachable!("Export command should be handled in main.rs");
        }
        Commands::LakeAdopt { .. } => {
            // Needs only a pool + STORAGE_PATH, so main.rs runs it before the client
            // stack is built.
            unreachable!("LakeAdopt command should be handled in main.rs");
        }

        Commands::Migrate { check } => {
            if check {
                // Preflight: report-and-exit, applying nothing. Non-zero exit
                // on divergence is the contract `virtues upgrade` relies on.
                let report = virtues.database.migration_check().await?;
                if !report.pending.is_empty() {
                    println!(
                        "pending: {} migration(s) this binary will apply ({}..{})",
                        report.pending.len(),
                        report.pending.first().unwrap(),
                        report.pending.last().unwrap()
                    );
                }
                if report.is_divergent() {
                    if !report.missing.is_empty() {
                        eprintln!(
                            "✖ divergence: migration(s) {:?} are applied in the database but \
                             missing from this binary — a branch/edge lineage this build does \
                             not carry. Upgrading across lineages strands them; to cross \
                             deliberately, reset the DB (`virtues db reset`) or restore a \
                             matching backup.",
                            report.missing
                        );
                    }
                    if !report.drifted.is_empty() {
                        eprintln!(
                            "✖ divergence: migration(s) {:?} have a different checksum in \
                             this binary than what was applied — the file changed after being \
                             applied somewhere.",
                            report.drifted
                        );
                    }
                    return Err(crate::Error::Other(
                        "migration lineage divergence — refusing (nothing was applied)"
                            .to_string(),
                    )
                    .into());
                }
                println!("✓ lineage OK — this binary can migrate this database");
            } else {
                println!("Running database migrations...");
                virtues.database.initialize().await?;
                println!("Migrations completed successfully");
                // The box's own migrations, after the schema's: `virtues
                // upgrade` runs this as root right after the flip, which is
                // what lets a release repair the filesystem of a box that
                // only ever upgrades in place. AFTER initialize(), so a
                // schema refusal rolls the release back without a half-run
                // repair muddying the picture; the repairs themselves never
                // fail this command (see the module doc), except by refusing
                // the release this binary is in.
                crate::cli::system_repairs::run().map_err(crate::Error::Other)?;
            }
        }

        Commands::Server { host, port } => {
            // Run migrations and seed data
            println!("Running migrations...");
            virtues.database.initialize().await?;
            println!("Migrations complete");

            println!("Seeding defaults...");
            crate::seeding::prod_seed::seed_production_data(&virtues.database).await?;
            println!("Seeding complete");
            println!();

            println!("Starting Virtues server on {}:{}", host, port);
            println!("API available at http://{}:{}/api", host, port);
            println!("Health check: http://{}:{}/health", host, port);
            println!();
            println!("Press Ctrl+C to stop");

            crate::server::run(virtues, &host, port).await?;
            // The server has stopped and flushed its saves. Exit here instead
            // of returning into the runtime's drop, which waits for every
            // `spawn_blocking` task to end — and a watcher that reads a device
            // forever never does. Every restart, so every self-update, sat out
            // systemd's 90s stop timeout and ended in SIGKILL.
            std::process::exit(0);
        }

        Commands::Status { json } => {
            if json {
                commands::status_json::print(&virtues)
                    .await
                    .map_err(|e| e.to_string())?;
            } else {
                commands::deploy::handle_status(&virtues)
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }

        Commands::ReportCrash => {
            // Handled in main.rs before the Virtues client is created — the
            // crash beacon only needs the env vars systemd passes; it
            // explicitly does NOT want to depend on a healthy DB pool (the
            // crash may BE the DB pool going down).
            unreachable!("ReportCrash command should be handled in main.rs");
        }

        Commands::Bringup => {
            commands::deploy::handle_bringup(&virtues)
                .await
                .map_err(|e| e.to_string())?;
        }


        Commands::Subscribe => {
            // Idempotent — sqlx::migrate skips applied steps. Without this,
            // a fresh box fails mid-subscribe on a missing `credentials`
            // table because no other startup path has been run yet.
            virtues.database.initialize().await?;
            commands::deploy::handle_subscribe(&virtues)
                .await
                .map_err(|e| e.to_string())?;
        }

        Commands::AccountLogin => {
            // Pairs with `virtues init`'s [1] Log in branch; same idempotent
            // migration guard as Subscribe so a standalone retry on a fresh
            // box doesn't hit a missing-table error mid-login.
            virtues.database.initialize().await?;
            commands::deploy::handle_login(&virtues)
                .await
                .map_err(|e| e.to_string())?;
        }

        Commands::ResolveEntities { hours } => {
            use crate::entity_resolution::{self, TimeWindow};
            println!("Running entity resolution for last {hours} hours...");
            let window = TimeWindow::from_lookback_hours(hours);
            println!("  window: {} → {}", window.start, window.end);
            let stats = entity_resolution::resolve_entities(&virtues.database, window, &mut None).await?;
            println!();
            println!("✅ Resolution complete");
            println!("   places_resolved: {}", stats.places_resolved);
            println!("   people_resolved: {}", stats.people_resolved);
            println!("   rows_read:       {}", stats.rows_read);
            println!("   duration:        {}ms", stats.duration_ms);
        }

        Commands::WarmModels => {
            unreachable!("WarmModels command should be handled in main.rs");
        }
        Commands::Doctor => {
            unreachable!("Doctor command should be handled in main.rs");
        }

        Commands::ComputeNovelty => {
            virtues.database.connect().await?;
            println!("Computing novelty scores for all days...");

            let pool = virtues.database.pool();

            // `wiki_days.date` is DATE, not TEXT. Decoding it as String made
            // this backfill fail on its very first row with a ColumnDecode
            // error — so the one manual escape hatch from the cron's
            // delete-then-score bug had itself never run.
            let dates: Vec<chrono::NaiveDate> = sqlx::query_scalar(
                "SELECT DISTINCT d.date FROM wiki_days d \
                 JOIN wiki_events e ON e.day_id = d.id \
                 WHERE e.event_summary IS NOT NULL AND e.event_summary != '' \
                 ORDER BY d.date"
            )
            .fetch_all(pool)
            .await?;

            println!("Found {} days with events to score", dates.len());

            let mut total_scored = 0u32;
            for (i, date) in dates.iter().enumerate() {
                let date = *date;

                match crate::dayline::novelty::compute_novelty_for_day(pool, date).await {
                    Ok(scored) => {
                        total_scored += scored;
                        if scored > 0 || (i + 1) % 10 == 0 {
                            println!("  {} — {} events scored ({}/{})", date, scored, i + 1, dates.len());
                        }
                    }
                    Err(e) => {
                        eprintln!("  {} — error: {}", date, e);
                    }
                }
            }

            println!("Event novelty: {} events scored across {} days.", total_scored, dates.len());

            // Topic/entity novelty
            println!("Computing topic/entity novelty...");
            let mut total_te = 0u32;
            for (i, date) in dates.iter().enumerate() {
                let date = *date;

                match crate::dayline::topic_entity_novelty::compute_topic_entity_novelty(pool, date).await {
                    Ok(updated) => {
                        total_te += updated;
                        if (i + 1) % 20 == 0 {
                            println!("  topic/entity: {}/{} days", i + 1, dates.len());
                        }
                    }
                    Err(e) => {
                        eprintln!("  {} — topic/entity error: {}", date, e);
                    }
                }
            }

            println!("Topic/entity novelty: {} events updated.", total_te);
        }

        Commands::AnnotateEvents => {
            virtues.database.connect().await?;
            println!("Annotating events (avg_hr, entities, source_record_types)...");

            let pool = virtues.database.pool();
            let dates: Vec<chrono::NaiveDate> = sqlx::query_scalar(
                "SELECT DISTINCT d.date FROM wiki_days d \
                 JOIN wiki_events e ON e.day_id = d.id ORDER BY d.date"
            )
            .fetch_all(pool)
            .await?;

            let mut total = 0u32;
            for date in &dates {
                match crate::dayline::annotate::annotate_events_for_day(pool, *date).await {
                    Ok(n) => total += n,
                    Err(e) => eprintln!("  {} — error: {}", date, e),
                }
            }
            println!("Annotated {} events across {} days.", total, dates.len());
        }

        Commands::SessionizeAudio { date } => {
            virtues.database.connect().await?;
            let pool = virtues.database.pool();

            let dates: Vec<chrono::NaiveDate> = if let Some(d) = date {
                vec![d.parse().map_err(|e| format!("bad date: {e}"))?]
            } else {
                sqlx::query_scalar(
                    "SELECT DISTINCT started_at::date FROM data_communication_transcription ORDER BY 1",
                )
                .fetch_all(pool)
                .await?
            };

            let mut total = 0u32;
            for d in &dates {
                match crate::sessionize::audio::sessionize_day(pool, *d).await {
                    Ok(n) => {
                        total += n;
                        println!("  {d}: {n} sessions");
                    }
                    Err(e) => eprintln!("  {d} — error: {e}"),
                }
            }
            println!("Sessionized {} audio sessions across {} day(s).", total, dates.len());
            return Ok(());
        }

        Commands::SessionizeMessages => {
            virtues.database.connect().await?;
            let o = crate::sessionize::messages::run_pass(
                virtues.database.pool(),
                crate::sessionize::messages::Scope::Everything,
                Vec::new(),
            )
            .await?;
            println!(
                "Cut {} conversations into {} sessions and {} exchanges; {} sessions removed; {} conversations failed.",
                o.conversations, o.written.sessions, o.written.exchanges, o.written.removed, o.failed
            );
            if o.failed > 0 {
                std::process::exit(1);
            }
        }

        Commands::SummarizeConversations { days, limit } => {
            virtues.database.connect().await?;
            let since = chrono::Utc::now() - chrono::Duration::days(days);
            let mut failed = 0;
            for kind in crate::sessionize::Kind::READ {
                let o = crate::sessionize::summaries::run_pass(virtues.database.pool(), kind, since, limit, false).await?;
                println!(
                    "{}: asked about {} conversations, {} titled, {} links to what they are about, {} tasks offered, {} changed while asked and left for later, {} failed.",
                    kind.record_type(),
                    o.asked,
                    o.written,
                    o.linked,
                    o.tasks_offered,
                    o.moved,
                    o.failed
                );
                failed += o.failed;
            }
            if failed > 0 {
                std::process::exit(1);
            }
        }

        Commands::SessionCheck { days } => {
            virtues.database.connect().await?;
            session_check::check(virtues.database.pool(), days).await?;
        }

        Commands::LabelGaps { count } => {
            virtues.database.connect().await?;
            session_check::label_gaps(virtues.database.pool(), count).await?;
        }

        Commands::SearchEval { set, k } => {
            virtues.database.connect().await?;
            search_eval::run(virtues.database.pool(), set, k).await?;
        }

        Commands::DaySummary { date, narrate_only, segment_only, from, to } => {
            // Connects, never migrates. A box snapshot whose `_sqlx_migrations`
            // checksums differ from this branch still runs: only a pending
            // migration refuses, and VIRTUES_SKIP_MIGRATIONS=1 skips even that.
            virtues.database.connect().await?;

            let pool = virtues.database.pool();

            // `--segment-only --from --to`: re-cut a backlog, oldest first, then
            // score what was re-cut. Scoring waits for every cut because each
            // day's novelty is measured against the days before it.
            if let (Some(from), Some(to)) = (from.as_deref(), to.as_deref()) {
                let parse = |s: &str, flag: &str| {
                    s.parse::<chrono::NaiveDate>()
                        .map_err(|e| format!("Invalid --{flag} '{s}': {e}"))
                };
                let days = crate::api::day_summary::days_between(parse(from, "from")?, parse(to, "to")?)?;
                println!("Re-cutting {} day(s), {from} to {to}, oldest first...", days.len());
                let mut cut = Vec::new();
                let mut failed = 0usize;
                for d in &days {
                    match crate::api::day_summary::recut_day(pool, *d).await {
                        Ok(r) if r.events > 0 => {
                            println!("  {d}  {} events ({} gap ops)", r.events, r.gap_ops);
                            cut.push(*d);
                        }
                        Ok(_) => println!(
                            "  {d}  not cut: too little recorded, or the day isn't over (no model call)"
                        ),
                        Err(e) => {
                            failed += 1;
                            eprintln!("  {d}  could not be cut, its old events stand: {e}");
                        }
                    }
                }

                println!("Scoring {} re-cut day(s) (annotate, novelty, autonomic, topic)...", cut.len());
                let mut unscored = 0usize;
                for d in &cut {
                    match crate::dayline::rescore_day(pool, *d).await {
                        Ok(n) => println!("  {d}  {n} events scored"),
                        Err(e) => {
                            unscored += 1;
                            eprintln!("  {d}  could not be scored: {e}");
                        }
                    }
                }
                println!(
                    "Re-cut {} of {} day(s); {failed} failed to cut, {unscored} failed to score.",
                    cut.len(),
                    days.len()
                );
                return Ok(());
            }

            // Resolve target date: explicit --date, or "today" in the user's profile tz.
            let target_date: chrono::NaiveDate = match date {
                Some(s) => s
                    .parse::<chrono::NaiveDate>()
                    .map_err(|e| format!("Invalid --date '{s}': {e}"))?,
                None => {
                    let tz_str = crate::api::profile::get_timezone(pool).await.ok().flatten();
                    if let Some(tz_name) = tz_str.as_deref() {
                        match tz_name.parse::<chrono_tz::Tz>() {
                            Ok(tz) => chrono::Utc::now().with_timezone(&tz).date_naive(),
                            Err(_) => chrono::Local::now().date_naive(),
                        }
                    } else {
                        chrono::Local::now().date_naive()
                    }
                }
            };

            // Resolve timezone for display formatting (events stored in UTC).
            let tz_for_display: Option<chrono_tz::Tz> = crate::api::profile::get_timezone(pool)
                .await
                .ok()
                .flatten()
                .and_then(|s| s.parse().ok());

            // `--segment-only`: re-run just the DETECTIVE and print the timeline —
            // no scoring, no narrative, no embedder. Clear the sources fingerprint
            // first so segmentation actually re-cuts even when sources are
            // unchanged (its idempotency check would otherwise no-op). For
            // inspecting how the detective segments a day, and its run-to-run
            // variance, in isolation.
            if segment_only {
                println!("Re-cutting {target_date} (audio sessions, detective, sleep, gaps)...");
                let r = crate::api::day_summary::recut_day(pool, target_date).await?;
                println!("  {} audio sessions", r.sessions);
                println!("  {} events", r.events);
                println!("  {} gap ops (slivers absorbed / transit labelled)", r.gap_ops);

                let day_id: Option<String> =
                    sqlx::query_scalar("SELECT id FROM wiki_days WHERE date = $1")
                        .bind(target_date)
                        .fetch_optional(pool)
                        .await?;
                if let Some(day_id) = day_id {
                    let events = crate::api::wiki_events::get_day_events(pool, day_id).await?;
                    println!();
                    println!("Event timeline ({}):", events.len());
                    for ev in &events {
                        let label = ev
                            .auto_label
                            .as_deref()
                            .or(ev.user_label.as_deref())
                            .unwrap_or("(no label)");
                        let (start_fmt, end_fmt) = if let Some(tz) = tz_for_display {
                            (
                                ev.start_time.with_timezone(&tz).format("%H:%M").to_string(),
                                ev.end_time.with_timezone(&tz).format("%H:%M").to_string(),
                            )
                        } else {
                            (
                                ev.start_time.format("%H:%M").to_string(),
                                ev.end_time.format("%H:%M").to_string(),
                            )
                        };
                        println!("  {start_fmt} → {end_fmt}  {label}");
                        if let Some(summary) =
                            ev.event_summary.as_ref().filter(|s| !s.trim().is_empty())
                        {
                            println!("                  {summary}");
                        }
                    }
                }
                return Ok(());
            }

            // The full nightly chain, in the SAME order the action runs it, so a
            // local run is a faithful reproduction (and the narrative actually sees
            // the scores). Order is load-bearing: segment DELETES and re-creates the
            // auto events, so every scoring step must follow it (guarded by
            // tests/day_pipeline.rs).
            //
            //   sessionize → DETECTIVE (Chat) → sleep → annotate → novelty →
            //   autonomic → topic/entity → DAY SUMMARY (Chat)
            //
            // `--narrate-only` skips everything up to narration and runs just
            // `narrate_day`, which reads the day's own record rather than its
            // events: no detective call, no embedder, no NPU. It writes a day
            // once, so a day already written prints why and stops.
            if !narrate_only {
                println!("Rolling audio chunks into sessions...");
                let sessions =
                    crate::sessionize::audio::sessionize_day(pool, target_date).await?;
                println!("  {sessions} audio sessions");

                println!("Segmenting {target_date} into events (detective)...");
                let n = crate::api::day_summary::segment_day_events(pool, target_date).await?;
                println!("  {n} events");

                // Scoring sits BETWEEN the two agents — it is what lets the narrative
                // name the day's most novel event.
                println!("Scoring events (sleep, gaps, annotate, novelty, autonomic, topic)...");
                crate::dayline::sleep::resolve_sleep_events(pool, target_date).await;
                // Settle the spine: absorb sub-15-min slivers, label transit. After
                // sleep, before scoring — so transit is scored like any event.
                let gap_ops = crate::dayline::gaps::classify_day_gaps(pool, target_date).await?;
                println!("  {gap_ops} gap ops (slivers absorbed / transit labelled)");
                crate::dayline::annotate::annotate_events_for_day(pool, target_date).await?;
                crate::dayline::novelty::compute_novelty_for_day(pool, target_date).await?;
                crate::dayline::autonomic_scoring::compute_autonomic_for_day(pool, target_date)
                    .await?;
                crate::dayline::topic_entity_novelty::compute_topic_entity_novelty(
                    pool,
                    target_date,
                )
                .await?;
            } else {
                println!("--narrate-only: skipping sessionize / detective / scoring");
            }

            println!("Narrating {target_date} (day summary)...");
            let day = match crate::api::day_summary::narrate_day(pool, target_date).await? {
                crate::api::day_summary::NarrateOutcome::Written(day) => day,
                other => {
                    println!();
                    println!("· {}", narration_note(target_date, &other));
                    return Ok(());
                }
            };

            println!();
            println!("✅ Day narrated — id={}", day.id);
            // The prose lives on the day's article page, and only there — the
            // legacy `autobiography` column and the view's fallback arm were
            // dropped in 0106.
            if let Some(prose) = day.article.as_ref() {
                println!();
                println!("Article:");
                for line in prose.lines() {
                    println!("  {line}");
                }
            }
            // Show events that were created
            let events = crate::api::wiki_events::get_day_events(pool, day.id.clone()).await?;
            println!();
            println!("Events ({}):", events.len());
            for ev in &events {
                let label = ev
                    .auto_label
                    .as_deref()
                    .or(ev.user_label.as_deref())
                    .unwrap_or("(no label)");
                let loc = ev
                    .auto_location
                    .as_deref()
                    .or(ev.user_location.as_deref())
                    .map(|l| format!(" @ {l}"))
                    .unwrap_or_default();
                let (start_fmt, end_fmt) = if let Some(tz) = tz_for_display {
                    (
                        ev.start_time.with_timezone(&tz).format("%H:%M").to_string(),
                        ev.end_time.with_timezone(&tz).format("%H:%M").to_string(),
                    )
                } else {
                    (
                        ev.start_time.format("%H:%M").to_string(),
                        ev.end_time.format("%H:%M").to_string(),
                    )
                };
                println!("  {start_fmt} → {end_fmt}  {label}{loc}");
                if let Some(summary) = ev.event_summary.as_ref().filter(|s| !s.trim().is_empty()) {
                    println!("                  {summary}");
                }
            }
        }

        Commands::ComputeAutonomic => {
            virtues.database.connect().await?;
            println!("Computing autonomic scores for all days...");

            let pool = virtues.database.pool();

            let dates: Vec<chrono::NaiveDate> = sqlx::query_scalar(
                "SELECT DISTINCT d.date FROM wiki_days d \
                 JOIN wiki_events e ON e.day_id = d.id \
                 WHERE e.avg_hr IS NOT NULL \
                 ORDER BY d.date"
            )
            .fetch_all(pool)
            .await?;

            println!("Found {} days with HR data to score", dates.len());

            let mut total_scored = 0u32;
            for (i, date) in dates.iter().enumerate() {
                let date = *date;


                match crate::dayline::autonomic_scoring::compute_autonomic_for_day(pool, date).await {
                    Ok(scored) => {
                        total_scored += scored;
                        if scored > 0 || (i + 1) % 10 == 0 {
                            println!("  {} — {} events scored ({}/{})", date, scored, i + 1, dates.len());
                        }
                    }
                    Err(e) => {
                        eprintln!("  {} — error: {}", date, e);
                    }
                }
            }

            println!("Autonomic scoring: {} events scored across {} days.", total_scored, dates.len());
        }
    }

    Ok(())
}

/// What `day-summary` says when narration did not write the page.
fn narration_note(
    date: chrono::NaiveDate,
    outcome: &crate::api::day_summary::NarrateOutcome,
) -> String {
    use crate::api::day_summary::{NarrateOutcome, SaveOutcome};
    const REWRITE: &str = "\"Rewrite this page\", in the day page's ⋯ menu, writes it again.";
    match outcome {
        NarrateOutcome::Written(_) => format!("{date}'s page is written."),
        NarrateOutcome::AlreadyWritten => {
            format!("{date} already has its page, so nothing was written. {REWRITE}")
        }
        NarrateOutcome::NotOver => format!(
            "{date} isn't over yet in its own timezone, so there is nothing to write. \
             Pass --date for a day that is."
        ),
        NarrateOutcome::NotEnough => {
            "Not enough of a day to write about: no page, and no model call.".to_string()
        }
        NarrateOutcome::Kept(SaveOutcome::KeptNever) => {
            "Upkeep is off for this day's page, so narration left it as it is.".to_string()
        }
        NarrateOutcome::Kept(SaveOutcome::KeptYourEdits) => format!(
            "This day's page has been edited by hand, so narration left it as it is. {REWRITE}"
        ),
        NarrateOutcome::Kept(SaveOutcome::KeptRemoved) => {
            "You removed this day's page, so narration wrote nothing. Open the day and choose \
             Write it again to have it written."
                .to_string()
        }
        NarrateOutcome::Kept(_) => format!(
            "This day's page has been opened in the editor, so narration left it as it is. {REWRITE}"
        ),
        NarrateOutcome::Busy => "Another writer is writing this day right now (the nightly \
             run, or a rewrite). Try again when it finishes."
            .to_string(),
        NarrateOutcome::Empty => {
            "The writer came back with an empty page, so nothing was saved.".to_string()
        }
    }
}
