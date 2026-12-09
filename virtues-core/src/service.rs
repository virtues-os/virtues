//! The service manager: systemd on Linux, launchd on a Mac.
//!
//! Every caller in core that starts, stops, restarts, enables, disables or
//! asks about one of the server's services goes through here, and so does
//! every hint that tells a person which command to run. The backend comes
//! from the install manifest's platform (`install_manifest::platform`), so a
//! dev checkout on a Mac, which has no manifest, still reads as Linux and
//! finds no `systemctl`, as it always has.
//!
//! Callers name a service by its Linux unit name (`virtues`, `virtues-embed`,
//! `postgresql`), and [`name`] gives this machine's name for it. On a Mac that
//! is a LaunchDaemon label (`com.virtues.server`, `com.virtues.embed`,
//! `com.virtues.postgres`), the names the installer writes into the manifest's
//! `units` list (`tools/virtues-installer/src/platform/launchd.rs`). A name
//! that is already a label passes through.
//!
//! ## launchd
//!
//! The services run with `KeepAlive`, so killing one only makes launchd start
//! it again. Stopping a service therefore unloads it (`launchctl bootout`),
//! and starting one loads it from its plist (`launchctl bootstrap`) or, when
//! it is loaded, kicks it (`launchctl kickstart`). Enabling and disabling set
//! launchd's own override, which `bootstrap` respects at the next boot.
//! There is no journal: each service writes to `<state root>/logs/<name>.log`,
//! which [`recent_log`] reads.
//!
//! ## Root verbs
//!
//! The server runs as the service user and asks for four commands to run as
//! root ([`RootVerb`]). On Linux it starts a transient unit with
//! `sudo -n systemd-run`, which also keeps the command alive while it
//! restarts the server. On a Mac the service user has no sudo, so the server
//! writes an empty file named for the verb into the request folder
//! (`paths::request_dir`), and the root `com.virtues.updater` job that
//! launchd starts for that folder runs `virtues <verb>`. The file's name is
//! the only thing a request can say.

use std::path::{Path, PathBuf};
use std::process::Command;

pub use virtues_helpers::service_units::{definition, is_installed, manager, name, Manager};
use virtues_helpers::service_units::{name_for, LABEL_PREFIX};

/// The root job that runs [`RootVerb`]s on a Mac.
pub const UPDATER_LABEL: &str = "com.virtues.updater";
/// The updater's log. It runs as root, so its log is outside the state root
/// (`UPDATER_LOG` in the installer's `launchd.rs`).
const UPDATER_LOG: &str = "/Library/Logs/Virtues/updater.log";

/// The port the server serves on, read from its unit's `ExecStart`
/// (`… server --host [::] --port 8000`) or its plist's wrapper script
/// (`… 'server' '--host' '[::]' '--port' '8000'`).
///
/// Parsed rather than hardcoded because the probe's failure mode is
/// asymmetric: an update that probes the wrong port rolls back a perfectly
/// good release. An unreadable definition, or one with no `--port`, falls
/// back to the 8000 the installer writes.
pub fn server_port() -> u16 {
    std::fs::read_to_string(definition("virtues"))
        .ok()
        .and_then(|text| port_in_definition(manager(), &text))
        .unwrap_or(DEFAULT_SERVER_PORT)
}

/// The port the installer gives the server.
const DEFAULT_SERVER_PORT: u16 = 8000;

/// `--port N` or `--port=N` from the line that starts the server: the unit's
/// `ExecStart=`, or the plist's line holding `exec`. Other lines are ignored,
/// so a port named elsewhere in the file is never taken for the server's.
fn port_in_definition(manager: Manager, text: &str) -> Option<u16> {
    let line = match manager {
        Manager::Systemd => text.lines().find(|l| l.trim_start().starts_with("ExecStart="))?,
        Manager::Launchd => text.lines().find(|l| l.contains("exec ") && l.contains("server"))?,
    };
    let mut it = line.split_whitespace().map(|t| t.trim_matches(|c| c == '\'' || c == '"'));
    while let Some(tok) = it.next() {
        if tok == "--port" {
            return it.next().map(|p| p.trim_end_matches("</string>")).and_then(|p| p.trim_matches('\'').parse().ok());
        }
        if let Some(p) = tok.strip_prefix("--port=") {
            return p.parse().ok();
        }
    }
    None
}

/// `launchctl`'s name for a system daemon.
fn target(label: &str) -> String {
    format!("system/{label}")
}

fn succeeds(cmd: &mut Command) -> bool {
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

fn systemctl(args: &[&str]) -> std::io::Result<bool> {
    Command::new("systemctl").args(args).status().map(|s| s.success())
}

fn launchctl(args: &[&str]) -> std::io::Result<bool> {
    Command::new("launchctl").args(args).output().map(|o| o.status.success())
}

/// Whether launchd has `label` loaded.
fn loaded(label: &str) -> bool {
    succeeds(Command::new("launchctl").args(["print", &target(label)]))
}

/// Start `unit`. `Ok(false)` when the manager refused, `Err` when it could
/// not be run at all.
pub fn start(unit: &str) -> std::io::Result<bool> {
    let name = name(unit);
    match manager() {
        Manager::Systemd => systemctl(&["start", &name]),
        Manager::Launchd => {
            if loaded(&name) {
                launchctl(&["kickstart", &target(&name)])
            } else {
                let plist = definition(unit);
                launchctl(&["bootstrap", "system", &plist.display().to_string()])
            }
        }
    }
}

/// Stop `unit`. Best-effort: a service that is not running is stopped.
pub fn stop(unit: &str) -> bool {
    let name = name(unit);
    match manager() {
        Manager::Systemd => systemctl(&["stop", &name]).unwrap_or(false),
        // `bootout` waits for the process to exit, up to the plist's
        // `ExitTimeOut`. Unloading is the only stop that `KeepAlive` honours.
        Manager::Launchd => !loaded(&name) || launchctl(&["bootout", &target(&name)]).unwrap_or(false),
    }
}

/// Restart `unit`, starting it if it is not running.
pub fn restart(unit: &str) -> bool {
    let name = name(unit);
    match manager() {
        Manager::Systemd => systemctl(&["restart", &name]).unwrap_or(false),
        Manager::Launchd => {
            if loaded(&name) {
                launchctl(&["kickstart", "-k", &target(&name)]).unwrap_or(false)
            } else {
                start(unit).unwrap_or(false)
            }
        }
    }
}

/// Start `unit` at every boot.
pub fn enable(unit: &str) -> bool {
    let name = name(unit);
    match manager() {
        Manager::Systemd => systemctl(&["enable", &name]).unwrap_or(false),
        Manager::Launchd => launchctl(&["enable", &target(&name)]).unwrap_or(false),
    }
}

/// Stop starting `unit` at boot, and stop it now.
pub fn disable_now(unit: &str) -> bool {
    let name = name(unit);
    match manager() {
        Manager::Systemd => systemctl(&["disable", "--now", &name]).unwrap_or(false),
        Manager::Launchd => {
            let disabled = launchctl(&["disable", &target(&name)]).unwrap_or(false);
            stop(unit) && disabled
        }
    }
}

/// Stop starting `unit` at boot, leaving it running.
pub fn disable(unit: &str) -> bool {
    let name = name(unit);
    match manager() {
        Manager::Systemd => systemctl(&["disable", &name]).unwrap_or(false),
        Manager::Launchd => launchctl(&["disable", &target(&name)]).unwrap_or(false),
    }
}

/// Have the manager read unit files again after one was written or removed.
/// launchd reads a plist when it loads it, so there is nothing to do there.
pub fn reload_definitions() -> bool {
    match manager() {
        Manager::Systemd => systemctl(&["daemon-reload"]).unwrap_or(false),
        Manager::Launchd => true,
    }
}

/// Whether `unit` is running. `None` when the manager cannot be asked, as in
/// a dev checkout with no `systemctl`.
pub fn is_active(unit: &str) -> Option<bool> {
    let name = name(unit);
    match manager() {
        // Exit 0 when active, 3 (or another code) otherwise.
        Manager::Systemd => Command::new("systemctl").args(["is-active", &name]).output().ok().map(|o| o.status.success()),
        Manager::Launchd => {
            let out = Command::new("launchctl").args(["print", &target(&name)]).output().ok()?;
            // Not loaded is a plain failure.
            Some(out.status.success() && launchd_is_running(&String::from_utf8_lossy(&out.stdout)))
        }
    }
}

/// Refuse while the server runs: for commands that drop tables it holds open
/// (`restore`, `reset`). A manager that cannot be asked, as in a dev
/// checkout, reads as stopped.
pub fn require_server_stopped() -> crate::Result<()> {
    if is_active("virtues") == Some(true) {
        return Err(crate::Error::Other(format!(
            "The server is running. Stop it first (`{}`) or re-run with --force.",
            stop_command("virtues")
        )));
    }
    Ok(())
}

/// Whether `launchctl print` output describes a running job. Its format is
/// not an interface, but `state = running` has been stable across releases.
fn launchd_is_running(print: &str) -> bool {
    print.lines().any(|l| l.trim() == "state = running")
}

/// The file a Mac service writes its output to. `None` on Linux, where the
/// output goes to the journal.
pub fn log_file(unit: &str) -> Option<PathBuf> {
    log_file_for(manager(), unit, &crate::paths::log_dir())
}

fn log_file_for(manager: Manager, unit: &str, log_dir: &Path) -> Option<PathBuf> {
    match manager {
        Manager::Systemd => None,
        Manager::Launchd => {
            let label = name_for(manager, unit);
            if label == UPDATER_LABEL {
                return Some(PathBuf::from(UPDATER_LOG));
            }
            let short = label.strip_prefix(LABEL_PREFIX).unwrap_or(&label);
            Some(log_dir.join(format!("{short}.log")))
        }
    }
}

/// The last `lines` lines `unit` wrote, message text only, or `None` when
/// there is no log to read (a dev checkout, or a log nobody can open).
pub fn recent_log(unit: &str, lines: usize) -> Option<String> {
    match manager() {
        Manager::Systemd => {
            let out = Command::new("journalctl")
                .args(["-u", &format!("{}.service", name(unit)), "--no-pager", "-o", "cat", "-n"])
                .arg(lines.to_string())
                .output()
                .ok()?;
            out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
        }
        Manager::Launchd => tail_file(&log_file(unit)?, lines),
    }
}

/// The last `lines` lines of `path`. Reads only the end of the file, since a
/// launchd log is never rotated by launchd itself and can grow large.
fn tail_file(path: &Path, lines: usize) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    // Lines of our JSON logs run to a few hundred bytes; read generously.
    let want = (lines as u64).saturating_mul(1024).min(len);
    file.seek(SeekFrom::Start(len - want)).ok()?;
    let mut buf = Vec::with_capacity(want as usize);
    file.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let mut all: Vec<&str> = text.lines().collect();
    // The first line is likely cut by the seek.
    if want < len && !all.is_empty() {
        all.remove(0);
    }
    let start = all.len().saturating_sub(lines);
    Some(all[start..].join("\n"))
}

// ── The commands a person runs ──────────────────────────────────────────────

/// What a person types to start `unit`.
pub fn start_command(unit: &str) -> String {
    let name = name(unit);
    match manager() {
        Manager::Systemd => format!("sudo systemctl start {name}"),
        Manager::Launchd => format!("sudo launchctl bootstrap system {}", definition(unit).display()),
    }
}

/// What a person types to stop `unit`.
pub fn stop_command(unit: &str) -> String {
    let name = name(unit);
    match manager() {
        Manager::Systemd => format!("sudo systemctl stop {name}"),
        Manager::Launchd => format!("sudo launchctl bootout {}", target(&name)),
    }
}

/// What a person types to restart `unit`.
pub fn restart_command(unit: &str) -> String {
    let name = name(unit);
    match manager() {
        Manager::Systemd => format!("sudo systemctl restart {name}"),
        Manager::Launchd => format!("sudo launchctl kickstart -k {}", target(&name)),
    }
}

/// What a person types to stop `unit` now and at every boot.
pub fn disable_now_command(unit: &str) -> String {
    let name = name(unit);
    match manager() {
        Manager::Systemd => format!("sudo systemctl disable --now {name}"),
        Manager::Launchd => format!(
            "sudo launchctl disable {t} && sudo launchctl bootout {t}",
            t = target(&name)
        ),
    }
}

/// What a person types to see whether `unit` is running.
pub fn status_command(unit: &str) -> String {
    let name = name(unit);
    match manager() {
        Manager::Systemd => format!("systemctl status {name}"),
        Manager::Launchd => format!("sudo launchctl print {}", target(&name)),
    }
}

/// What a person types to read `unit`'s recent output, the last `lines` of
/// it, or to follow it when `lines` is `None`.
pub fn log_command(unit: &str, lines: Option<u32>) -> String {
    log_command_for(manager(), unit, lines, &crate::paths::log_dir())
}

fn log_command_for(manager: Manager, unit: &str, lines: Option<u32>, log_dir: &Path) -> String {
    let name = name_for(manager, unit);
    match (manager, lines) {
        (Manager::Systemd, Some(n)) => format!("journalctl -u {name} -n {n}"),
        (Manager::Systemd, None) => format!("journalctl -u {name} -f"),
        (Manager::Launchd, n) => {
            let file = log_file_for(manager, unit, log_dir).unwrap_or_default();
            match n {
                Some(n) => format!("tail -n {n} {}", file.display()),
                None => format!("tail -f {}", file.display()),
            }
        }
    }
}

/// What a person types to find `pattern` in `unit`'s output.
pub fn log_search_command(unit: &str, pattern: &str) -> String {
    let name = name(unit);
    match manager() {
        Manager::Systemd => format!("journalctl -u {name} -g {pattern}"),
        Manager::Launchd => {
            let file = log_file(unit).unwrap_or_default();
            format!("grep {pattern} {}", file.display())
        }
    }
}

// ── Root verbs ──────────────────────────────────────────────────────────────

/// The commands the server may have run as root. They are the
/// `UPDATE_COMMANDS` the Mac updater accepts (`launchd.rs` in the installer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootVerb {
    Prepare,
    AutoUpdate,
    Activate,
    Update,
}

impl RootVerb {
    /// The `virtues` subcommand.
    pub fn as_str(self) -> &'static str {
        match self {
            RootVerb::Prepare => "prepare",
            RootVerb::AutoUpdate => "auto-update",
            RootVerb::Activate => "activate",
            RootVerb::Update => "update",
        }
    }

    /// The request file's name on a Mac, which its result carries back.
    ///
    /// The Mac updater runs only the names in the list its installer wrote,
    /// and an update never rewrites that list. A list from before the command
    /// was renamed has `upgrade` and no `update`, so `Update` goes by its old
    /// name unless `takes_update` says this Mac's updater has the new one.
    // TODO(2026-12-09): migrate to `update` alone once no installed Mac has
    // an updater without it.
    fn request_name(self, takes_update: bool) -> &'static str {
        match self {
            RootVerb::Update if !takes_update => "upgrade",
            verb => verb.as_str(),
        }
    }

    /// The transient unit it runs under on Linux. An activation and an
    /// update share one, since either restarts the server and they must not
    /// overlap.
    pub fn unit(self) -> &'static str {
        match self {
            RootVerb::Prepare => "virtues-prepare",
            RootVerb::AutoUpdate => "virtues-auto-update",
            RootVerb::Activate | RootVerb::Update => crate::cli::update::UPDATE_UNIT,
        }
    }
}

/// The installed CLI the root verbs run.
const BINARY_PATH: &str = "/usr/local/bin/virtues";

/// Ask for `verb` to run as root, outside the server's own service, and
/// return at once. The answer names where its output goes: the transient
/// unit on Linux, the updater job on a Mac.
///
/// `description` labels the transient unit on Linux. The argv is fixed in
/// both backends, so nothing from a request reaches a root command line.
pub fn request_root_verb(verb: RootVerb, description: &str) -> crate::Result<String> {
    match manager() {
        Manager::Systemd => {
            let output = Command::new("sudo")
                // -n: never prompt. Without a grant this fails at once with a
                // readable error instead of waiting on a password prompt.
                .args(["-n", "systemd-run", "--unit", verb.unit(), "--collect", "--description", description])
                .args([BINARY_PATH, verb.as_str()])
                .output()
                .map_err(|e| crate::Error::Other(format!("could not invoke sudo systemd-run: {e}")))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(crate::Error::Other(match stderr.trim() {
                    "" => format!("systemd-run exited {}", output.status),
                    detail => detail.to_string(),
                }));
            }
            Ok(verb.unit().to_string())
        }
        Manager::Launchd => {
            let name = verb.request_name(updater_takes_update());
            write_request(&crate::paths::request_dir(), name)?;
            note_requested(&requested_path(), name, chrono::Utc::now());
            Ok(UPDATER_LABEL.to_string())
        }
    }
}

/// Whether this Mac's updater runs `update`, from the plist its installer
/// wrote. An unreadable plist reads as no, and the old name still works.
fn updater_takes_update() -> bool {
    std::fs::read_to_string(definition(UPDATER_LABEL)).is_ok_and(|plist| plist_takes_update(&plist))
}

/// Whether the updater's list of commands, `prepare|auto-update|…)` in its
/// shell program, names `update` on its own (not `auto-update`).
fn plist_takes_update(plist: &str) -> bool {
    plist.contains("|update|") || plist.contains("|update)")
}

/// How a root verb the updater ran on a Mac ended, from the file it writes
/// after each one: `<state root>/update-results/<verb>.json`, root's and
/// replaced by a rename (the installer's `launchd.rs`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RootResult {
    pub verb: String,
    pub exit_status: i64,
    pub finished_at: chrono::DateTime<chrono::Utc>,
    /// The command's output, cut to its end ([`RESULT_OUTPUT_MAX`]).
    pub output: String,
}

impl RootResult {
    pub fn succeeded(&self) -> bool {
        self.exit_status == 0
    }
}

/// How much of a result's output Settings gets: the end, where an error is.
const RESULT_OUTPUT_MAX: usize = 4000;

/// When the server last asked for each verb: `update-requests.json` in the
/// state root, written by the server, so a result older than the request it
/// answers is never read as that request's outcome.
fn requested_path() -> PathBuf {
    crate::paths::data_dir().join("update-requests.json")
}

fn results_dir() -> PathBuf {
    crate::paths::data_dir().join("update-results")
}

fn note_requested(path: &Path, name: &str, at: chrono::DateTime<chrono::Utc>) {
    let mut map: std::collections::BTreeMap<String, chrono::DateTime<chrono::Utc>> =
        std::fs::read(path).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
    map.insert(name.to_string(), at);
    let Ok(body) = serde_json::to_vec(&map) else { return };
    let tmp = path.with_extension("json.tmp");
    // Best-effort: without it a result is read whatever its age, which is
    // what happens before the first request too.
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// The newest result the updater wrote for any verb that answers the latest
/// request for it. `None` on Linux, where a root verb's outcome is in its
/// transient unit's journal, and when nothing has finished since it was asked
/// for.
pub fn last_root_result() -> Option<RootResult> {
    if manager() != Manager::Launchd {
        return None;
    }
    last_root_result_in(&results_dir(), &requested_path(), updater_takes_update())
}

fn last_root_result_in(results: &Path, requested: &Path, takes_update: bool) -> Option<RootResult> {
    let asked: std::collections::BTreeMap<String, chrono::DateTime<chrono::Utc>> =
        std::fs::read(requested).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
    [RootVerb::Prepare, RootVerb::AutoUpdate, RootVerb::Activate, RootVerb::Update]
        .into_iter()
        .filter_map(|verb| {
            let name = verb.request_name(takes_update);
            let raw = std::fs::read(results.join(format!("{name}.json"))).ok()?;
            let mut result: RootResult = serde_json::from_slice(&raw).ok()?;
            if result.verb != name {
                return None;
            }
            // The result's time is whole seconds; the request's is not.
            if let Some(at) = asked.get(name) {
                if result.finished_at.timestamp() < at.timestamp() {
                    return None;
                }
            }
            if result.output.len() > RESULT_OUTPUT_MAX {
                let mut cut = result.output.len() - RESULT_OUTPUT_MAX;
                while !result.output.is_char_boundary(cut) {
                    cut += 1;
                }
                result.output = result.output[cut..].to_string();
            }
            Some(result)
        })
        .max_by_key(|r| r.finished_at)
}

/// Put the request file for `verb` into `queue`. A request already waiting
/// is the same request, so finding the file there is success.
fn write_request(queue: &Path, name: &str) -> crate::Result<()> {
    if !queue.is_dir() {
        return Err(crate::Error::Other(format!(
            "the update request folder {} is missing, so the update can't be started. \
             Run the installer again to restore it.",
            queue.display()
        )));
    }
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    open.open(queue.join(name))
        .map(drop)
        .map_err(|e| crate::Error::Other(format!("could not write the update request in {}: {e}", queue.display())))
}

/// Whether this process runs as root, from the effective uid.
#[cfg(unix)]
pub fn running_as_root() -> bool {
    // SAFETY: geteuid takes no arguments and cannot fail.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(not(unix))]
pub fn running_as_root() -> bool {
    false
}

/// Whether process `pid` exists. A pid we may not signal (another user's)
/// exists too.
#[cfg(unix)]
pub fn process_exists(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 checks for the process and sends nothing.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
pub fn process_exists(_pid: u32) -> bool {
    false
}

/// A name for this boot of the machine, different after every restart: the
/// first part of Linux's boot id, or the boot time in hex elsewhere. Neither
/// contains a `-`. `None` when neither can be read.
pub fn boot_id() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        let first = id.trim().split('-').next().unwrap_or_default();
        (!first.is_empty()).then(|| first.to_string())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let booted = sysinfo::System::boot_time();
        (booted > 0).then(|| format!("{booted:x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use virtues_helpers::service_units::definition_for;

    #[test]
    fn linux_unit_names_become_the_installers_labels_on_a_mac() {
        for (unit, label) in [
            ("virtues", "com.virtues.server"),
            ("virtues.service", "com.virtues.server"),
            ("postgresql", "com.virtues.postgres"),
            ("virtues-embed", "com.virtues.embed"),
            ("virtues-embed-next", "com.virtues.embed-next"),
            ("com.virtues.updater", "com.virtues.updater"),
        ] {
            assert_eq!(name_for(Manager::Launchd, unit), label, "{unit}");
        }
        assert_eq!(name_for(Manager::Systemd, "virtues"), "virtues");
        assert_eq!(name_for(Manager::Systemd, "virtues-embed.service"), "virtues-embed");
    }

    #[test]
    fn each_manager_has_its_own_definition_files() {
        assert_eq!(definition_for(Manager::Systemd, "virtues"), PathBuf::from("/etc/systemd/system/virtues.service"));
        assert_eq!(
            definition_for(Manager::Launchd, "virtues"),
            PathBuf::from("/Library/LaunchDaemons/com.virtues.server.plist")
        );
    }

    #[test]
    fn a_mac_service_logs_where_its_plist_says() {
        let logs = Path::new("/usr/local/var/virtues/logs");
        assert_eq!(log_file_for(Manager::Systemd, "virtues", logs), None);
        assert_eq!(
            log_file_for(Manager::Launchd, "virtues", logs),
            Some(PathBuf::from("/usr/local/var/virtues/logs/server.log"))
        );
        assert_eq!(
            log_file_for(Manager::Launchd, "com.virtues.postgres", logs),
            Some(PathBuf::from("/usr/local/var/virtues/logs/postgres.log"))
        );
        assert_eq!(log_file_for(Manager::Launchd, UPDATER_LABEL, logs), Some(PathBuf::from(UPDATER_LOG)));
        assert_eq!(
            log_command_for(Manager::Launchd, "virtues", Some(50), logs),
            "tail -n 50 /usr/local/var/virtues/logs/server.log"
        );
        assert_eq!(log_command_for(Manager::Systemd, "virtues", None, logs), "journalctl -u virtues -f");
    }

    #[test]
    fn launchd_print_says_whether_the_job_runs() {
        let running = "system/com.virtues.server = {\n\tactive count = 1\n\tstate = running\n\tpid = 412\n}";
        let waiting = "system/com.virtues.server = {\n\tactive count = 0\n\tstate = not running\n}";
        assert!(launchd_is_running(running));
        assert!(!launchd_is_running(waiting));
    }

    #[test]
    fn the_verbs_are_the_ones_the_mac_updater_accepts() {
        let names: Vec<&str> =
            [RootVerb::Prepare, RootVerb::AutoUpdate, RootVerb::Activate, RootVerb::Update].map(RootVerb::as_str).into();
        assert_eq!(names, ["prepare", "auto-update", "activate", "update"]);
        assert_eq!(RootVerb::Activate.unit(), RootVerb::Update.unit());
    }

    /// A Mac whose updater predates the rename gets the old name; one whose
    /// installer wrote both gets the new one. `auto-update` alone is no sign.
    #[test]
    fn a_mac_gets_update_only_when_its_updater_runs_it() {
        let old = "case \"$request\" in prepare|auto-update|activate|upgrade) commands=";
        let new = "case \"$request\" in prepare|auto-update|activate|update|upgrade) commands=";
        assert!(!plist_takes_update(old));
        assert!(plist_takes_update(new));
        assert_eq!(RootVerb::Update.request_name(plist_takes_update(old)), "upgrade");
        assert_eq!(RootVerb::Update.request_name(plist_takes_update(new)), "update");
        assert_eq!(RootVerb::AutoUpdate.request_name(false), "auto-update");
    }

    #[test]
    fn a_request_is_an_empty_file_named_for_its_verb() {
        let dir = tempfile::tempdir().unwrap();
        let queue = dir.path().join("requests");
        assert!(write_request(&queue, "update").is_err(), "no queue, no request");
        std::fs::create_dir(&queue).unwrap();
        write_request(&queue, "update").unwrap();
        write_request(&queue, "update").expect("a waiting request is the same request");
        let names: Vec<String> =
            std::fs::read_dir(&queue).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["update"]);
        assert_eq!(std::fs::metadata(queue.join("update")).unwrap().len(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_request_never_follows_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let queue = dir.path().join("requests");
        std::fs::create_dir(&queue).unwrap();
        let elsewhere = dir.path().join("elsewhere");
        std::os::unix::fs::symlink(&elsewhere, queue.join("prepare")).unwrap();
        assert!(write_request(&queue, "prepare").is_err());
        assert!(!elsewhere.exists());
    }

    #[test]
    fn this_process_exists_and_a_huge_pid_does_not() {
        assert!(process_exists(std::process::id()));
        assert!(!process_exists(0));
        assert!(!process_exists(u32::MAX));
    }

    /// The unit the Linux installer writes.
    const LINUX_UNIT: &str = "\
[Service]
Type=simple
ExecStartPre=/bin/sh -c 'until /usr/local/share/virtues/postgres/18/bin/pg_isready -h /var/lib/virtues-postgres/run -t 1; do sleep 1; done'
ExecStart=/usr/local/bin/virtues server --host [::] --port 8000
TimeoutStartSec=120
";

    /// The `ProgramArguments` the Mac installer writes, as `launchd.rs`
    /// renders them.
    const MAC_PLIST: &str = "\
\t<key>ProgramArguments</key>
\t<array>
\t\t<string>/bin/sh</string>
\t\t<string>-c</string>
\t\t<string>until '/usr/local/share/virtues/postgres/18/bin/pg_isready' -h '/usr/local/var/virtues-postgres/run' -t 1 &gt;/dev/null 2&gt;&amp;1; do sleep 1; done; exec '/usr/local/bin/virtues' 'server' '--host' '[::]' '--port' '8000'</string>
\t</array>
";

    #[test]
    fn reads_the_port_each_installer_writes() {
        assert_eq!(port_in_definition(Manager::Systemd, LINUX_UNIT), Some(8000));
        assert_eq!(port_in_definition(Manager::Launchd, MAC_PLIST), Some(8000));
        let edited = LINUX_UNIT.replace("--port 8000", "--port 9123");
        assert_eq!(port_in_definition(Manager::Systemd, &edited), Some(9123));
        let edited = LINUX_UNIT.replace("--port 8000", "--port=9123");
        assert_eq!(port_in_definition(Manager::Systemd, &edited), Some(9123));
        let edited = MAC_PLIST.replace("'--port' '8000'", "'--port' '9123'");
        assert_eq!(port_in_definition(Manager::Launchd, &edited), Some(9123));
    }

    #[test]
    fn only_the_line_that_starts_the_server_counts() {
        let unit = "[Service]\nEnvironment=SOME_PORT=--port 1234\nExecStart=/usr/local/bin/virtues server --port 8000\n";
        assert_eq!(port_in_definition(Manager::Systemd, unit), Some(8000));
        assert_eq!(port_in_definition(Manager::Systemd, "[Service]\nExecStart=/usr/local/bin/virtues server\n"), None);
        assert_eq!(port_in_definition(Manager::Systemd, "[Unit]\nDescription=x\n"), None);
    }

    #[test]
    fn a_result_older_than_its_request_is_not_its_outcome() {
        use chrono::TimeZone;
        let dir = tempfile::tempdir().unwrap();
        let results = dir.path().join("update-results");
        std::fs::create_dir(&results).unwrap();
        let requested = dir.path().join("update-requests.json");
        let write = |verb: &str, status: i64, at: &str| {
            let body = format!(r#"{{"verb":"{verb}","exit_status":{status},"finished_at":"{at}","output":"line one\nline two"}}"#);
            std::fs::write(results.join(format!("{verb}.json")), body).unwrap();
        };
        assert_eq!(last_root_result_in(&results, &requested, false), None);

        write("upgrade", 3, "2026-11-23T10:00:00Z");
        let found = last_root_result_in(&results, &requested, false).expect("no request yet, so any result counts");
        assert!(!found.succeeded());
        assert_eq!(found.output, "line one\nline two");

        note_requested(&requested, RootVerb::Update.request_name(false), chrono::Utc.with_ymd_and_hms(2026, 11, 23, 11, 0, 0).unwrap());
        assert_eq!(last_root_result_in(&results, &requested, false), None, "the 10:00 result predates the 11:00 request");

        write("upgrade", 0, "2026-11-23T11:02:00Z");
        write("prepare", 0, "2026-11-23T09:00:00Z");
        let found = last_root_result_in(&results, &requested, false).unwrap();
        assert_eq!((found.verb.as_str(), found.succeeded()), ("upgrade", true), "the newest answering result");

        std::fs::write(results.join("activate.json"), r#"{"verb":"upgrade","exit_status":0,"finished_at":"2026-11-23T12:00:00Z","output":""}"#).unwrap();
        assert_eq!(last_root_result_in(&results, &requested, false).unwrap().finished_at.to_rfc3339(), "2026-11-23T11:02:00+00:00", "a file whose verb disagrees with its name is ignored");
    }

    #[test]
    fn a_boot_id_is_one_word() {
        let id = boot_id().expect("this machine has a boot");
        assert!(!id.is_empty() && !id.contains('-'), "{id}");
        assert_eq!(boot_id().as_deref(), Some(id.as_str()), "stable within a boot");
    }

    #[test]
    fn a_tail_keeps_the_last_whole_lines() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("server.log");
        let body: String = (0..5000).map(|i| format!("line {i}\n")).collect();
        std::fs::write(&log, body).unwrap();
        assert_eq!(tail_file(&log, 3).unwrap(), "line 4997\nline 4998\nline 4999");
        std::fs::write(&log, "one\ntwo\n").unwrap();
        assert_eq!(tail_file(&log, 10).unwrap(), "one\ntwo");
    }
}
