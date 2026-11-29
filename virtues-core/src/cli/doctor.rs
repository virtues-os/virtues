//! `virtues doctor` — the box examined.
//!
//! Five ledgers (Inference, Reach, Data disk, This Mac, Diagnostics) and one
//! verdict. Data disk is printed only on a server whose Postgres cluster was
//! moved to a data disk, and This Mac only on a Mac. The editorial rules:
//!
//! 1. **Say each fact once.** The old report printed the global IPv6 three
//!    times (class line, headline, network line); here every fact has one row.
//! 2. **End with a verdict.** The last block is `✓ healthy` or the issue
//!    list — the user shouldn't have to diff ten rows against a mental model
//!    of "good" to learn that `relay: LAN-only` is the problem.
//! 3. **Every issue names its remedy** as a runnable command. Doctor is a
//!    to-do list, not a readout.
//! 4. **Exit code = diagnosis.** Errors exit 1 so `virtues doctor && …`
//!    composes; warnings (unclaimed box) stay exit 0.
//!
//! Doctor never binds the iroh endpoint and treats the DB as optional: an
//! unreadable database is itself a finding ("unknown", with the
//! run-as-the-box-user remedy), never silently-authoritative zeros.

use console::style;

use super::ui;
use crate::inference_report::{ModelSource, ResolutionReport};

/// Run the full report. Returns the process exit code.
pub async fn run() -> i32 {
    let mut issues = ui::Issues::new();
    ui::section("Doctor");
    print_inference(&crate::inference_report::resolution_report(), &mut issues);
    probe_inference(&mut issues).await;
    print_reach(&mut issues).await;
    print_data_disk(&mut issues);
    print_this_mac();
    print_diagnostics();
    issues.verdict()
}

/// The Diagnostics ledger — the one thing a running box sends anywhere.
///
/// Never an issue: default-on crash reporting is a choice we made, not a
/// fault to remedy. It is here because it was disclosed nowhere a person
/// would look. `main.rs` claimed the box collected no telemetry at all, the
/// installer says nothing, and the only honest readout was a field in
/// `virtues status --json` that you had to already suspect to go find. If we
/// are going to post a journal tail off the box by default, the tool people
/// are told to run when they are worried has to say so.
///
/// Unlike Data disk, this prints on every server: the beacon does not care
/// what hardware it is running on.
fn print_diagnostics() {
    ui::subsection("Diagnostics");
    if super::diag::enabled() {
        let host = crate::virtues_api::atlas_url()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .split('/')
            .next()
            .unwrap_or("the cloud")
            .to_string();
        ui::kv(
            "crash report",
            &format!("on — exit status and 50 journal lines to {host}"),
        );
        ui::kv("turn off", &format!("VIRTUES_DIAG=off in {}", crate::box_env::installed_path().display()));
    } else {
        ui::kv("crash report", "off — VIRTUES_DIAG opts out of cloud diagnostics");
    }
    // True in both branches, and the point of saying it: opting out costs
    // you nothing locally.
    ui::kv("local record", &format!("always — {}", crate::service::log_search_command("virtues", "box.crashed")));
}

/// What about the Mac itself decides when the server runs, on a server
/// installed on a Mac. It reads settings and never changes them, and nothing
/// here is an issue: each is the owner's choice for their own Mac.
///
/// FileVault: with it on, a Mac that restarts after a power cut waits at the
/// unlock screen, and no LaunchDaemon on the data volume starts until someone
/// logs in. A planned restart through a macOS update or `fdesetup
/// authrestart` unlocks once by itself. Doctor says so and never suggests
/// turning FileVault off.
fn print_this_mac() {
    if crate::install_manifest::platform() != crate::install_manifest::Platform::Macos {
        return;
    }
    ui::subsection("This Mac");
    let status = std::process::Command::new("/usr/bin/fdesetup")
        .arg("status")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    match status.as_deref().and_then(parse_filevault) {
        Some(true) => ui::kv("FileVault", FILEVAULT_ON),
        Some(false) => ui::kv("FileVault", "off"),
        None => ui::kv("FileVault", "unknown (couldn't read fdesetup status)"),
    }
}

const FILEVAULT_ON: &str = "on. After a power cut, Virtues starts only once someone logs in on this Mac, \
     and a macOS update or `sudo fdesetup authrestart` restarts it without that wait.";

/// Whether `fdesetup status` says FileVault is on. Its first line is
/// `FileVault is On.` or `FileVault is Off.`, and progress lines can follow
/// while the disk is encrypting or decrypting. The installer's pre-flight
/// reads it the same way (`platform/macos.rs`).
fn parse_filevault(s: &str) -> Option<bool> {
    s.lines().map(str::trim).find_map(|l| {
        if l.starts_with("FileVault is On") {
            Some(true)
        } else if l.starts_with("FileVault is Off") {
            Some(false)
        } else {
            None
        }
    })
}

/// The data disk, on a server whose Postgres cluster was moved onto one.
///
/// Prints nothing on an ordinary install, where the state root is a plain
/// directory and the cluster sits on the distro's own path, both correctly.
/// The disk is the one failure that looks like health: a server whose data
/// disk never mounted runs, serves, and quietly writes to the boot disk.
/// See `crate::data_disk`.
fn print_data_disk(issues: &mut ui::Issues) {
    let Some(cluster) = crate::data_disk::relocated_cluster_dir() else {
        return;
    };
    ui::subsection("Data disk");
    match crate::data_disk::status() {
        crate::data_disk::DataDisk::Mounted => ui::kv("data disk", "mounted"),
        crate::data_disk::DataDisk::OnRoot => ui::kv("data disk", "on the root filesystem"),
        crate::data_disk::DataDisk::Missing => {
            ui::kv("data disk", "MISSING");
            issues.error(
                "the data disk is not mounted, and your Postgres data is on it. \
                 Nothing is lost, but the server can't read it",
                Some("check that the disk is connected, then: sudo systemctl reboot"),
            );
        }
    }
    ui::kv("postgres", &format!("{} (on the data disk)", cluster.display()));
}

/// The Inference ledger. Shared with `virtues warm-models`, which prints it
/// before pulling anything so the user sees what's about to be exercised.
pub fn print_inference(r: &ResolutionReport, issues: &mut ui::Issues) {
    ui::subsection("Inference");
    ui::kv("accelerator", &r.accelerator);
    ui::kv("precision", &r.precision);
    match &r.models_dir {
        Some(d) => ui::kv("models dir", &d.display().to_string()),
        None => ui::kv("models dir", "unset"),
    }
    for m in &r.models {
        // The on-disk path is models dir + gguf file — both already on
        // screen — so the row carries status, not the path again.
        let value = match &m.source {
            ModelSource::Baked(_) => {
                format!("{}  {}  {}", m.repo, m.gguf_file, style("✓").green())
            }
            ModelSource::Download => {
                issues.error(
                    format!("model not on disk: {}", m.gguf_file),
                    Some("re-run the installer to fetch it: curl -fsSL https://virtues.com/sh | sudo sh"),
                );
                format!(
                    "{}  {}  {}",
                    m.repo,
                    m.gguf_file,
                    style("✖ missing").red()
                )
            }
        };
        ui::kv(m.name, &value);
    }
}

/// The liveness half of the Inference ledger: is anything actually SERVING?
///
/// `print_inference` above reports on-disk model artifacts, which is a different
/// question and was for a long time the only one doctor asked. A box whose
/// embedding daemon had been crash-looping for ten days still printed green
/// ticks, because its model files were exactly where the installer had put them.
/// Files on disk are necessary and nowhere near sufficient, and a ✓ that can't
/// tell the difference is worse than no row at all — it is what someone reads
/// when they go looking for the cause of failing search.
///
/// `/health` is the cheap signal: llama-server returns 200 once the GGUF is
/// loaded, which means "this endpoint can answer right now", the thing being
/// claimed.
///
/// It is not, however, the *only* signal, and treating it as one was a bug: the
/// route is llama-server's, not part of the OpenAI shape. Ollama — which the
/// installer recommends first for NVIDIA and x86 CPU — answers 404 on `/health`
/// and serves `/v1/embeddings` flawlessly, so a perfectly working box read as
/// `✖ not serving`. A row that condemns a healthy endpoint sends someone to
/// restart a unit that was never broken.
///
/// So three states, not two. 2xx is serving. A non-2xx (or a `/health` that
/// isn't there to answer) falls through to the work the endpoint actually
/// exists to do — a one-input embed — and that verdict is the row. Only when both fail is the endpoint down.
///
/// Errors, not warnings: with no embed endpoint there is no indexing and no
/// semantic retrieval, and doctor's exit code should say so.
async fn probe_inference(issues: &mut ui::Issues) {
    crate::http_client::ensure_crypto_provider();
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            ui::kv("endpoints", &format!("{} unprobed ({e})", style("⚠").yellow()));
            return;
        }
    };
    // The fallback probe runs real inference, so it needs a real budget — a
    // cold CPU model can spend several seconds on its first token. Only built
    // because a separate timeout is the whole point; the 3s client above stays
    // right for `/health`, which is meant to be instant.
    let work_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .ok();

    // The unit that owns the endpoint differs by profile, and a remedy that
    // names the wrong service is a remedy that wastes someone's evening.
    let base = endpoint("VIRTUES_EMBED_URL", crate::search::embedder::resolve_base_url());
    let unit = crate::inference_report::serving_unit(&base);
    {
        let health = format!("{base}/health");
        // Distinguish "nothing is listening" from "listening but not ready"
        // from "listening, working, and simply has no /health route": the first
        // is a dead unit, the second is a model that won't load, and the third
        // is a healthy Ollama. They send the operator to three different
        // places, one of which is "nowhere, it's fine".
        let health_answer = client.get(&health).send().await;
        let healthy = matches!(&health_answer, Ok(r) if r.status().is_success());
        let (mark, finding) = if healthy {
            (style("✓ serving").green().to_string(), None)
        } else {
            // `/health` didn't vouch for it. Ask it to do the actual job.
            match work_probe(work_client.as_ref(), &base).await {
                Ok(()) => (
                    style("✓ serving (no /health)").green().to_string(),
                    None,
                ),
                Err(why) => match &health_answer {
                    Ok(r) => (
                        style(format!("✖ unhealthy ({})", r.status())).red().to_string(),
                        Some(format!(
                            "embed endpoint answered {} at {base} and {why}",
                            r.status()
                        )),
                    ),
                    Err(_) => (
                        style("✖ not serving").red().to_string(),
                        Some(format!("nothing serving at {base} ({why})")),
                    ),
                },
            }
        };
        // The label stays inside `ui::kv`'s 12-column leader so the value lines
        // up with the rows above it.
        ui::kv("embed live", &format!("{base}  {mark}"));
        // Not a warning: the owner chose this server. It is here so the
        // command line shows what Settings → Search shows.
        let host = crate::search::embedder::url_host(&base);
        match crate::search::embedder::locality(&base).await {
            crate::search::embedder::Locality::Local => {
                ui::kv("embed host", &format!("{host}, on this machine or your network"))
            }
            crate::search::embedder::Locality::Public => ui::kv(
                "embed host",
                &format!("{host}, outside your network. It receives the text this server indexes"),
            ),
            crate::search::embedder::Locality::Unknown => {
                ui::kv("embed host", &format!("{host}, couldn't be looked up"))
            }
        }
        if let Some(what) = finding {
            issues.error(
                format!("{what} — semantic search is unavailable"),
                Some(&format!(
                    "{}; {}",
                    crate::service::status_command(&unit),
                    crate::service::log_command(&unit, Some(50))
                )),
            );
        }
    }
}

/// Ask the endpoint to do its actual job.
///
/// This is the authoritative liveness answer — `/health` is only a shortcut to
/// it — and it is the same call `HttpEmbedder::new` makes at startup, so a
/// green row here means the server will come up rather than merely that a
/// socket is open.
///
/// Deliberately cheap (one short input) and deliberately shaped like the
/// installer's setup probe (`mode.rs::validate_manual`), so setup and doctor cannot
/// disagree about the same server. The body is inspected, not just the status:
/// a 200 carrying an error object is a shape we have shipped before, and it
/// must not read as green.
async fn work_probe(client: Option<&reqwest::Client>, base: &str) -> Result<(), String> {
    let Some(client) = client else {
        return Err("its probe client could not be built".to_string());
    };
    let path = "/v1/embeddings";
    let body = serde_json::json!({ "input": ["doctor probe"], "model": embed_model() });

    let resp = match client.post(format!("{base}{path}")).json(&body).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => return Err(format!("its {path} probe answered {}", r.status())),
        Err(e) => return Err(format!("its {path} probe failed ({e})")),
    };
    let payload: serde_json::Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => return Err(format!("its {path} probe returned unparseable JSON ({e})")),
    };

    // Accepts both OpenAI-style shapes the embedder does: a `data` array of
    // rows, or a bare top-level row array.
    let served = payload
        .get("data")
        .and_then(|d| d.as_array())
        .or_else(|| payload.as_array())
        .and_then(|rows| rows.first())
        .and_then(|row| row.get("embedding"))
        .and_then(|e| e.as_array())
        .is_some_and(|v| !v.is_empty());
    if served {
        Ok(())
    } else {
        Err(format!("its {path} probe returned no usable result"))
    }
}

/// The routing key doctor's embed probe should send. Ignored by llama.cpp
/// (it serves whatever it loaded) and load-bearing for Ollama-style servers
/// that route by model name — so it is resolved from the same two places as
/// the URLs, for the same reason `endpoint` exists.
fn embed_model() -> String {
    std::env::var("VIRTUES_EMBED_MODEL")
        .ok()
        .or_else(|| crate::box_env::get("VIRTUES_EMBED_MODEL"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string())
}

/// The endpoint doctor should probe.
///
/// The search modules' `resolve_base_url` reads only the process environment.
/// That is right for the server, which systemd starts with the box
/// `EnvironmentFile`, and wrong here: `sudo virtues doctor` inherits none of it,
/// so a box pointed at a remote endpoint would be probed at the loopback
/// default and reported broken. Fall back to the box env file the way `upgrade`
/// already does for its own paths.
fn endpoint(key: &str, from_process_env: String) -> String {
    if std::env::var(key).is_ok() {
        return from_process_env;
    }
    crate::box_env::get(key)
        .map(|s| s.trim_end_matches('/').to_string())
        .unwrap_or(from_process_env)
}

/// The relay as the running server resolved it, from its public health
/// reading.
async fn running_relay() -> Result<RunningRelay, Unread> {
    #[derive(serde::Deserialize)]
    struct Health {
        reach: Option<RunningRelay>,
    }
    let client = crate::http_client::base_builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
        .map_err(|_| Unread::NoAnswer)?;
    let url = format!("http://127.0.0.1:{}/api/box/health", super::upgrade::service_port());
    let res = client.get(&url).send().await.map_err(|_| Unread::NoAnswer)?;
    let health: Health = res.json().await.map_err(|_| Unread::NoAnswer)?;
    health.reach.ok_or(Unread::OlderServer)
}

/// Why doctor has no relay reading.
enum Unread {
    NoAnswer,
    /// It answered without the `reach` field: a server binary older than this
    /// command, still running after an install.
    OlderServer,
}

#[derive(serde::Deserialize)]
struct RunningRelay {
    relay_url: Option<String>,
    connected: bool,
}

/// The Reach ledger: local network facts, the relay the running server
/// resolved, then the iroh legs read from the DB.
async fn print_reach(issues: &mut ui::Issues) {
    let net = crate::net_check::compute_net_status();
    ui::subsection("Reach");
    match net.ipv4_source {
        Some(a) => ui::kv("lan", &a.to_string()),
        None => ui::kv("lan", "none"),
    }
    match net.ipv6_global {
        Some(a) => ui::kv("ipv6", &format!("{a} (global)")),
        None => ui::kv("ipv6", "none"),
    }
    if let Some(b) = &net.byo {
        let addr = b.addr.map(|a| format!(" ({a})")).unwrap_or_default();
        ui::kv("byo", &format!("{}{addr} — devices can dial this address", b.ifname));
    }
    if matches!(net.class, crate::net_check::NetClass::Unknown) {
        issues.error(
            "no internet connection detected",
            Some("check the box's network link, then re-run: virtues doctor"),
        );
    }

    // The iroh legs (endpoint id, relay home, allowlist) live in the DB;
    // doctor runs in a separate process that never binds the endpoint.
    let report = match crate::setup::recommended_config()
        .ok()
        .and_then(|cfg| crate::database::Database::new(&cfg.database_url).ok())
    {
        Some(db) => crate::relay::reach_report(db.pool()).await,
        None => crate::relay::ReachReport {
            db_reachable: false,
            endpoint_id: None,
            allowlisted_devices: None,
        },
    };

    if !report.db_reachable {
        ui::kv("iroh node", "unknown");
        ui::kv("relay", "unknown");
        ui::kv("devices", "unknown");
        issues.error(
            "couldn't read the box database — reach state unknown",
            Some(&format!(
                "run as the box user: sudo -u {} virtues doctor",
                crate::install_manifest::service_user()
            )),
        );
        return;
    }

    match &report.endpoint_id {
        Some(eid) => {
            // Middle-ellipsize on a TTY (head+tail is how humans compare
            // keys); piped output keeps the full id for support pastes.
            let shown = if ui::tty() {
                ui::ellipsize_middle(eid, 24)
            } else {
                eid.clone()
            };
            ui::kv("iroh node", &shown);
        }
        None => {
            ui::kv("iroh node", "not provisioned");
            issues.warn(
                "iroh identity not provisioned yet (first boot mints it)",
                Some(&format!("start the service: {}", crate::service::start_command("virtues"))),
            );
        }
    }
    // The relay comes from the running server, not the database: the stored
    // config is empty on an unclaimed box, which still uses the built-in
    // relay, so reading the database reported a working box as LAN-only.
    let relay = running_relay().await;
    match &relay {
        Ok(r) => match (&r.relay_url, r.connected) {
            (Some(u), true) => ui::kv("relay", &format!("{u}  {}", style("✓ connected").green())),
            (Some(u), false) => {
                ui::kv("relay", &format!("{u}  {}", style("⚠ not connected").yellow()));
                issues.warn(
                    "the server isn't connected to its relay, so devices away from this network can't reach it",
                    Some(&format!(
                        "check the internet connection; {}",
                        crate::service::log_search_command("virtues", "iroh")
                    )),
                );
            }
            (None, _) => ui::kv("relay", "off — devices reach this server on its own network only"),
        },
        Err(Unread::NoAnswer) => {
            ui::kv("relay", "unknown");
            issues.warn(
                "the server didn't answer on this machine, so its relay state is unknown",
                Some(&crate::service::status_command("virtues")),
            );
        }
        Err(Unread::OlderServer) => {
            ui::kv("relay", "unknown — the running server predates this reading");
            issues.warn(
                "the running server is older than this command",
                Some(&format!("restart it: {}", crate::service::restart_command("virtues"))),
            );
        }
    }
    match report.allowlisted_devices {
        Some(n) => ui::kv("devices", &format!("{n} paired")),
        None => {
            // The database answered `SELECT 1` and then failed this query —
            // rare, but it must not render as "0 paired", which reads as a
            // fact about the box rather than a failure to look.
            ui::kv("devices", "unknown");
            issues.error(
                "couldn't read the device allowlist",
                Some(&format!("check the box logs: {}", crate::service::log_command("virtues", Some(200)))),
            );
        }
    }
    // 0 devices while the relay is down shares a root cause with the relay
    // warning above, so it only becomes its own finding once that leg is fine.
    if report.allowlisted_devices == Some(0) && relay.as_ref().is_ok_and(|r| r.connected) {
        issues.warn(
            "no devices on the allowlist",
            Some("pair one: virtues device add"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filevault_state_parses() {
        assert_eq!(parse_filevault("FileVault is On.\n"), Some(true));
        assert_eq!(parse_filevault("FileVault is Off.\n"), Some(false));
        assert_eq!(parse_filevault("FileVault is On.\nEncryption in progress: Percent completed = 41.2\n"), Some(true));
        assert_eq!(parse_filevault(""), None);
    }

    /// The line explains the wait and the way past it, and never points at
    /// turning FileVault off.
    #[test]
    fn the_filevault_line_never_suggests_turning_it_off() {
        let line = FILEVAULT_ON.to_lowercase();
        assert!(line.contains("authrestart"));
        assert!(!line.contains("turn off") && !line.contains("disable"));
    }
}
