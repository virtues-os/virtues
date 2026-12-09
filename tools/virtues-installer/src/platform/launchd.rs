//! LaunchDaemon property lists for the macOS server. They are built as values
//! and rendered to XML with no I/O, so they can be tested on any machine.
//!
//! Each daemon is `/Library/LaunchDaemons/<label>.plist`:
//!
//! - `com.virtues.postgres` runs the Postgres the macOS release bundles, as
//!   its own account `_virtuespg` (`platform::postgres`).
//! - `com.virtues.server` runs `virtues server` with the arguments systemd
//!   gives it on Linux.
//! - `com.virtues.embed` runs the embedding sidecar. Like the Linux unit, it
//!   exists only when search runs on this machine's CPU (bundled inference).
//! - `com.virtues.updater` runs as root when the server asks for an update.
//!
//! The server advertises itself on the network (`server::presence` in core),
//! so no daemon here does.
//!
//! All but the updater run as `_virtues` with `KeepAlive`, so launchd starts them
//! again `ThrottleInterval` seconds after they exit, as `Restart=` does under
//! systemd. launchd has no ordering between jobs, so the server waits for
//! Postgres itself, as its Linux unit's `ExecStartPre` does. launchd has no
//! `StartLimitBurst` either, so a daemon that can never start is retried at
//! that interval for good, and its log says why.

use std::path::{Path, PathBuf};

use super::macos::{self, MacOs};
use super::shell::sh_quote;
use super::{embed_sidecar_args, postgres as pg, Platform, SERVER_ARGS};
use crate::config::InstallConfig;
use crate::mode::InferenceMode;

pub(crate) const POSTGRES: &str = "com.virtues.postgres";
pub(crate) const SERVER: &str = "com.virtues.server";
pub(crate) const EMBED: &str = "com.virtues.embed";
pub(crate) const UPDATER: &str = "com.virtues.updater";

/// Every label the macOS install has ever loaded, so a re-run can unload one
/// it no longer wants (the embedding sidecar after a move to manual
/// inference).
pub(crate) const ALL: [&str; 4] = [POSTGRES, SERVER, EMBED, UPDATER];

/// Where launchd loads system daemons from at boot.
const DAEMONS_DIR: &str = "/Library/LaunchDaemons";

/// The folder of the updater's log. It runs as root, so its log lives in a
/// directory only root can write. A log in the service account's directory
/// would let that account point the file at anything root can write.
pub(crate) const UPDATER_LOG_DIR: &str = "/Library/Logs/Virtues";
const UPDATER_LOG: &str = "/Library/Logs/Virtues/updater.log";

/// The plist file a label is loaded from.
pub(crate) fn plist_path(label: &str) -> PathBuf {
    Path::new(DAEMONS_DIR).join(format!("{label}.plist"))
}

/// The commands the server may ask the updater for, by writing an empty file
/// with that name into the update queue. They are the subcommands core's
/// `api::updates` runs as root through `systemd-run` on Linux. `upgrade` is
/// the old name of `update`: a server from before the rename sends it, and
/// a server sends `update` only once it reads `update` in this list
/// (`service::request_name` in core).
pub(crate) const UPDATE_COMMANDS: [&str; 5] = ["prepare", "auto-update", "activate", "update", "upgrade"];

/// A property list value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    String(String),
    Bool(bool),
    Integer(i64),
    Array(Vec<Value>),
    Dict(Vec<(&'static str, Value)>),
}

fn string(s: impl Into<String>) -> Value {
    Value::String(s.into())
}

fn path(p: &Path) -> Value {
    Value::String(p.display().to_string())
}

/// The Mac app's bundle id. With it on a job, macOS names Virtues in
/// System Settings, General, Login Items and in its "can run in the
/// background" notice, where it otherwise names the signing developer. It
/// applies when the app is installed; without the app the key is ignored.
const APP_BUNDLE_ID: &str = "com.virtues.desktop";

fn associated_app() -> (&'static str, Value) {
    ("AssociatedBundleIdentifiers", strings(vec![APP_BUNDLE_ID.to_string()]))
}

fn strings(items: Vec<String>) -> Value {
    Value::Array(items.into_iter().map(Value::String).collect())
}

pub(crate) struct LaunchDaemon {
    pub label: &'static str,
    keys: Vec<(&'static str, Value)>,
}

impl LaunchDaemon {
    pub fn path(&self) -> PathBuf {
        plist_path(self.label)
    }

    /// The plist file's contents.
    pub fn plist(&self) -> String {
        render(&self.keys)
    }

    #[cfg(test)]
    fn get(&self, key: &str) -> Option<&Value> {
        self.keys.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }
}

/// Every daemon the macOS install loads, in the order to load them.
pub(crate) fn daemons(cfg: &InstallConfig, inference: &InferenceMode) -> Vec<LaunchDaemon> {
    let mut all = vec![postgres(cfg), server(cfg)];
    if matches!(inference, InferenceMode::Bundled) {
        all.push(embed(cfg));
    }
    all.push(updater(cfg));
    all
}

/// A daemon that runs as the service account and is kept alive.
fn service(
    label: &'static str,
    program: Vec<String>,
    cfg: &InstallConfig,
    extra: Vec<(&'static str, Value)>,
) -> LaunchDaemon {
    let name = label.trim_start_matches("com.virtues.");
    let log = macos::log_dir(cfg).join(format!("{name}.log"));
    kept_alive(label, program, MacOs::LAYOUT.service_user, &cfg.data_dir, &log, extra)
}

/// A daemon that runs as `user` from `dir`, writes to `log`, and is kept
/// alive.
fn kept_alive(
    label: &'static str,
    program: Vec<String>,
    user: &str,
    dir: &Path,
    log: &Path,
    extra: Vec<(&'static str, Value)>,
) -> LaunchDaemon {
    let log = path(log);
    let mut keys = vec![
        ("Label", string(label)),
        associated_app(),
        ("ProgramArguments", strings(program)),
        ("UserName", string(user)),
        ("GroupName", string(user)),
        ("WorkingDirectory", path(dir)),
        ("RunAtLoad", Value::Bool(true)),
        ("KeepAlive", Value::Bool(true)),
        // The Linux units restart after RestartSec=5.
        ("ThrottleInterval", Value::Integer(5)),
        ("StandardOutPath", log.clone()),
        ("StandardErrorPath", log),
    ];
    keys.extend(extra);
    LaunchDaemon { label, keys }
}

/// Postgres as its own account, from its own root, on its socket only.
pub(crate) fn postgres(cfg: &InstallConfig) -> LaunchDaemon {
    kept_alive(
        POSTGRES,
        pg::server_argv(cfg),
        cfg.postgres_user,
        &cfg.postgres_root,
        &pg::log_dir(cfg).join("postgres.log"),
        // launchd stops a daemon with SIGTERM, which is Postgres's smart
        // shutdown: it waits for the server's connections to close. launchd's
        // default of 20 seconds before SIGKILL can cut that short and leave
        // crash recovery for the next start.
        vec![("ExitTimeOut", Value::Integer(120))],
    )
}

fn server(cfg: &InstallConfig) -> LaunchDaemon {
    // Wait for Postgres on its socket, then become the server. `exec` keeps
    // the server the process launchd watches.
    let mut exec = vec![sh_quote(&cfg.binary_path().display().to_string())];
    exec.extend(SERVER_ARGS.map(sh_quote));
    let script = format!(
        "until {} -h {} -d virtues -U virtues -t 1 >/dev/null 2>&1; do sleep 1; done; exec {}",
        sh_quote(&pg::tool(cfg, "pg_isready").display().to_string()),
        sh_quote(&pg::socket_dir(cfg).display().to_string()),
        exec.join(" "),
    );
    let program = vec!["/bin/sh".to_string(), "-c".to_string(), script];
    // launchd has no `EnvironmentFile=`. The server loads the env file itself
    // at start, from where the install manifest puts the state root
    // (`box_env::path_for_startup` in core), so the plist names no path.
    let env = vec![
        // launchd starts jobs with /usr/bin:/bin:/usr/sbin:/sbin, and the
        // tools the release ships are in the prefix.
        (
            "PATH",
            string(format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", cfg.install_prefix.join("bin").display())),
        ),
    ];
    service(SERVER, program, cfg, vec![("EnvironmentVariables", Value::Dict(env))])
}

fn embed(cfg: &InstallConfig) -> LaunchDaemon {
    let mut program = vec![cfg.llama_binary_path().display().to_string()];
    program.extend(embed_sidecar_args(&cfg.models_dir().join(&cfg.embed_gguf)));
    service(EMBED, program, cfg, Vec::new())
}

/// `com.virtues.updater`: runs as root, started by launchd whenever the
/// update queue directory has anything in it.
///
/// Installing a release writes under `/usr/local` as root, and the server runs
/// as `_virtues`. On Linux the server asks systemd for a transient root unit
/// through sudo. Here it writes a request file into the queue instead, and
/// this job runs `virtues <command>` for each request named in
/// [`UPDATE_COMMANDS`]. So the only thing a write into the queue can put on a
/// root command line is one of those four words. The job removes every entry
/// whatever its name, because launchd starts it again for as long as the
/// directory isn't empty. Running as its own job also keeps an update alive
/// while it restarts the server, which is what the transient unit is for on
/// Linux.
///
/// The queue is inside the state root, which the service account owns, so
/// that account can replace the queue with a link to any folder. The script
/// therefore works inside the folder it changed into and refuses unless that
/// folder is the queue itself (see [`updater_script`]).
///
/// Each command's result goes to `<state root>/update-results/<verb>.json`
/// ([`updater_script`] gives the format), for the server to read.
///
/// Core doesn't write these requests yet. Its macOS update path will have to.
fn updater(cfg: &InstallConfig) -> LaunchDaemon {
    let queue = macos::update_queue_dir(cfg);
    let results = macos::update_results_dir(cfg);
    let log = string(UPDATER_LOG);
    LaunchDaemon {
        label: UPDATER,
        keys: vec![
            ("Label", string(UPDATER)),
            associated_app(),
            (
                "ProgramArguments",
                strings(vec![
                    "/bin/sh".to_string(),
                    "-c".to_string(),
                    updater_script(&queue, &results, &cfg.binary_path(), MacOs::LAYOUT.service_user),
                ]),
            ),
            ("QueueDirectories", Value::Array(vec![path(&queue)])),
            ("WorkingDirectory", string("/")),
            ("StandardOutPath", log.clone()),
            ("StandardErrorPath", log),
        ],
    }
}

/// The updater's shell program: take every entry out of `queue`, then run
/// `bin <entry name>` from `/` for the names in [`UPDATE_COMMANDS`]. The
/// three globs also match names that start with a dot.
///
/// The queue is in the state root, which belongs to the service account, so
/// that account can replace the queue with a link to any folder. It cannot
/// replace the state root itself, whose own folder is root's, so the queue's
/// real path is fixed. The real-path check is what makes the script safe: it
/// changes into the queue and compares where it landed with that real path.
/// A link to another folder fails the comparison, and nothing in it is
/// removed or run. Entries are removed by name inside the folder the script is in, so a
/// swap after the check still can't point a removal anywhere else. The
/// commands run from `/` because the CLI reads a `.env` in its working
/// folder, and the queue is the service account's.
///
/// After each command it writes `<results>/<verb>.json`, one JSON object:
///
/// ```json
/// {"verb":"upgrade","exit_status":0,"finished_at":"2026-11-23T10:00:00Z","output":"…"}
/// ```
///
/// `exit_status` is the command's exit status, `finished_at` UTC, and
/// `output` its last 40 lines of output, with control characters and any
/// bytes that aren't UTF-8 dropped. The file replaces the one before it with
/// a rename, so a reader sees a whole result or the previous one. `results`
/// is checked the way the queue is, and the script makes it root's, with the
/// service account's group, before writing in it (0750, the file 0640), so
/// the service account, and no other, can read the
/// result and cannot point the write anywhere else. It is outside the queue,
/// which the script empties. A result that can't be written is reported in
/// the updater's log, and the command has still run.
fn updater_script(queue: &Path, results: &Path, bin: &Path, group: &str) -> String {
    let group = sh_quote(group);
    let q = sh_quote(&queue.display().to_string());
    let r = sh_quote(&results.display().to_string());
    let bin = sh_quote(&bin.display().to_string());
    [
        format!("queue={q}"),
        format!("results={r}"),
        "real=$(cd -P \"${queue%/*}\" && pwd -P)/${queue##*/} || exit 1".to_string(),
        "real_results=$(cd -P \"${results%/*}\" && pwd -P)/${results##*/} || exit 1".to_string(),
        "record() {".to_string(),
        "  [ -d \"$results\" ] || [ -L \"$results\" ] || mkdir \"$results\" || return 1".to_string(),
        "  ( cd -P \"$results\" || exit 1".to_string(),
        "    if [ \"$(pwd -P)\" != \"$real_results\" ]; then".to_string(),
        "      echo \"$results is not the results folder, so no result was written\" >&2".to_string(),
        "      exit 1".to_string(),
        "    fi".to_string(),
        format!("    if [ \"$(id -u)\" = 0 ]; then chown 0:{group} . || exit 1; fi"),
        "    chmod 750 . || exit 1".to_string(),
        "    rm -f -- \"./.$1.json.new\"".to_string(),
        "    set -C".to_string(),
        "    { printf '{\"verb\":\"%s\",\"exit_status\":%s,\"finished_at\":\"%s\",\"output\":\"' \"$1\" \"$2\" \"$(date -u +%Y-%m-%dT%H:%M:%SZ)\"".to_string(),
        "      tail -n 40 \"$3\" | LC_ALL=C tr -d '\\000-\\010\\013-\\037\\177' | LC_ALL=C tr '\\011' ' ' \\".to_string(),
        "        | { iconv -c -f UTF-8 -t UTF-8 2>/dev/null || true; } \\".to_string(),
        "        | sed -e 's/\\\\/\\\\\\\\/g' -e 's/\"/\\\\\"/g' | awk 'NR > 1 { printf \"\\\\n\" } { printf \"%s\", $0 }'".to_string(),
        "      printf '\"}\\n'".to_string(),
        "    } > \"./.$1.json.new\" || exit 1".to_string(),
        "    chmod 640 \"./.$1.json.new\" && mv -f -- \"./.$1.json.new\" \"./$1.json\"".to_string(),
        "  )".to_string(),
        "}".to_string(),
        "cd -P \"$queue\" || exit 0".to_string(),
        "if [ \"$(pwd -P)\" != \"$real\" ]; then".to_string(),
        "  echo \"$queue is not the request folder, so no request was read\" >&2".to_string(),
        "  exit 1".to_string(),
        "fi".to_string(),
        "commands=".to_string(),
        "for request in * .[!.]* ..?*; do".to_string(),
        "  [ -e \"$request\" ] || [ -L \"$request\" ] || continue".to_string(),
        "  rm -rf -- \"./$request\"".to_string(),
        format!("  case \"$request\" in {}) commands=\"$commands $request\" ;; esac", UPDATE_COMMANDS.join("|")),
        "done".to_string(),
        "cd / || exit 1".to_string(),
        "for command in $commands; do".to_string(),
        "  out=$(mktemp /tmp/virtues-update.XXXXXX) || exit 1".to_string(),
        format!("  {bin} \"$command\" > \"$out\" 2>&1"),
        "  status=$?".to_string(),
        "  cat \"$out\"".to_string(),
        "  record \"$command\" \"$status\" \"$out\" || echo \"no result was written for $command\" >&2".to_string(),
        "  rm -f -- \"$out\"".to_string(),
        "done".to_string(),
    ]
    .join("\n")
}

fn render(keys: &[(&'static str, Value)]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n",
    );
    write_dict(&mut out, keys, 0);
    out.push_str("</plist>\n");
    out
}

fn write_dict(out: &mut String, keys: &[(&'static str, Value)], depth: usize) {
    let tabs = "\t".repeat(depth);
    out.push_str(&format!("{tabs}<dict>\n"));
    for (key, value) in keys {
        out.push_str(&format!("{tabs}\t<key>{}</key>\n", escape(key)));
        write_value(out, value, depth + 1);
    }
    out.push_str(&format!("{tabs}</dict>\n"));
}

fn write_value(out: &mut String, value: &Value, depth: usize) {
    let tabs = "\t".repeat(depth);
    match value {
        Value::String(s) => out.push_str(&format!("{tabs}<string>{}</string>\n", escape(s))),
        Value::Bool(true) => out.push_str(&format!("{tabs}<true/>\n")),
        Value::Bool(false) => out.push_str(&format!("{tabs}<false/>\n")),
        Value::Integer(n) => out.push_str(&format!("{tabs}<integer>{n}</integer>\n")),
        Value::Array(items) => {
            out.push_str(&format!("{tabs}<array>\n"));
            for item in items {
                write_value(out, item, depth + 1);
            }
            out.push_str(&format!("{tabs}</array>\n"));
        }
        Value::Dict(keys) => write_dict(out, keys, depth),
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac() -> InstallConfig {
        InstallConfig::at(&MacOs::LAYOUT, MacOs::LAYOUT.prefix.into(), MacOs::LAYOUT.data_dir.into())
    }

    fn by_label(all: &[LaunchDaemon], label: &str) -> usize {
        all.iter().position(|d| d.label == label).unwrap_or_else(|| panic!("no {label}"))
    }

    fn args(daemon: &LaunchDaemon) -> Vec<String> {
        match daemon.get("ProgramArguments") {
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => panic!("argument {other:?} is not a string"),
                })
                .collect(),
            other => panic!("ProgramArguments is {other:?}"),
        }
    }

    #[test]
    fn the_services_run_as_the_service_account_and_are_kept_alive() {
        let all = daemons(&mac(), &InferenceMode::Bundled);
        let labels: Vec<&str> = all.iter().map(|d| d.label).collect();
        assert_eq!(labels, [POSTGRES, SERVER, EMBED, UPDATER]);
        assert!(labels.iter().all(|l| ALL.contains(l)));

        for label in [POSTGRES, SERVER, EMBED] {
            let d = &all[by_label(&all, label)];
            // Postgres runs as its own account, never the server's.
            let user = if label == POSTGRES { "_virtuespg" } else { "_virtues" };
            assert_eq!(d.get("Label"), Some(&string(label)));
            assert_eq!(d.get("UserName"), Some(&string(user)), "{label}");
            assert_eq!(d.get("GroupName"), Some(&string(user)), "{label}");
            assert_eq!(d.get("KeepAlive"), Some(&Value::Bool(true)), "{label}");
            assert_eq!(d.get("RunAtLoad"), Some(&Value::Bool(true)), "{label}");
            assert_eq!(d.path(), Path::new("/Library/LaunchDaemons").join(format!("{label}.plist")));
        }
    }

    #[test]
    fn each_service_runs_what_its_linux_unit_runs() {
        let cfg = mac();
        let all = daemons(&cfg, &InferenceMode::Bundled);

        let server = &all[by_label(&all, SERVER)];
        assert_eq!(
            args(server),
            [
                "/bin/sh",
                "-c",
                "until '/usr/local/share/virtues/postgres/18/bin/pg_isready' -h '/usr/local/var/virtues-postgres/run' \
                 -d virtues -U virtues -t 1 >/dev/null 2>&1; do sleep 1; done; \
                 exec '/usr/local/bin/virtues' 'server' '--host' '[::]' '--port' '8000'"
            ]
        );
        let parsed = std::process::Command::new("/bin/sh").arg("-n").arg("-c").arg(&args(server)[2]).status();
        assert!(parsed.unwrap().success(), "the server's wrapper is valid sh");
        let Some(Value::Dict(env)) = server.get("EnvironmentVariables") else {
            panic!("the server has no environment");
        };
        assert_eq!(env, &[("PATH", string("/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"))]);

        let embed = &all[by_label(&all, EMBED)];
        let mut expected = vec!["/usr/local/bin/llama-server".to_string()];
        expected.extend(embed_sidecar_args(Path::new(
            "/usr/local/var/virtues/models/embeddinggemma-2-Q8_0.gguf",
        )));
        assert_eq!(args(embed), expected);
        assert!(args(embed).windows(2).any(|w| w == ["--host", "127.0.0.1"]), "loopback only");

        let postgres = &all[by_label(&all, POSTGRES)];
        assert_eq!(
            args(postgres),
            [
                "/usr/local/share/virtues/postgres/18/bin/postgres",
                "-D",
                "/usr/local/var/virtues-postgres/data",
                "-k",
                "/usr/local/var/virtues-postgres/run",
                "-c",
                "listen_addresses=",
            ]
        );
        assert_eq!(postgres.get("StandardErrorPath"), Some(&string("/usr/local/var/virtues-postgres/logs/postgres.log")));

    }

    #[test]
    fn the_embedding_sidecar_exists_only_for_bundled_inference() {
        let manual = InferenceMode::Manual {
            embed_url: "http://127.0.0.1:11434".to_string(),
            embed_model: "embeddinggemma".to_string(),
        };
        let labels: Vec<&str> = daemons(&mac(), &manual).iter().map(|d| d.label).collect();
        assert_eq!(labels, [POSTGRES, SERVER, UPDATER]);
    }

    #[test]
    fn the_updater_runs_as_root_on_its_queue() {
        let cfg = mac();
        let updater = updater(&cfg);
        assert_eq!(updater.get("UserName"), None, "no UserName means root");
        assert_eq!(updater.get("KeepAlive"), None);
        assert_eq!(updater.get("RunAtLoad"), None);
        assert_eq!(
            updater.get("QueueDirectories"),
            Some(&Value::Array(vec![string("/usr/local/var/virtues/requests")]))
        );
        assert_eq!(updater.get("StandardOutPath"), Some(&string(UPDATER_LOG)));
        let program = args(&updater);
        assert_eq!(program[..2], ["/bin/sh", "-c"]);
        assert!(program[2].contains("case \"$request\" in prepare|auto-update|activate|update|upgrade) "));
        assert!(program[2].contains("\ncd / || exit 1\nfor command in $commands; do\n"));
        assert!(program[2].contains("\n  '/usr/local/bin/virtues' \"$command\" > \"$out\" 2>&1\n"));
        assert!(program[2].contains("results='/usr/local/var/virtues/update-results'"));
    }

    /// A stand-in `virtues` that appends its first argument and its working
    /// folder to `ran`, at `cfg.binary_path()`, prints a line a result has to
    /// escape, and fails `upgrade` with status 3.
    fn stand_in_virtues(cfg: &InstallConfig, ran: &Path) {
        let bin = cfg.binary_path();
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        let script = format!(
            "#!/bin/sh\necho \"$1 $(pwd)\" >> {}\nprintf 'line one\\n\"quoted\" \\\\ back\\tslash ∴\\n'\n[ \"$1\" = upgrade ] && exit 3\nexit 0\n",
            sh_quote(&ran.display().to_string())
        );
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    fn run_updater(cfg: &InstallConfig, cwd: &Path) -> std::process::ExitStatus {
        std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(updater_script(
                &macos::update_queue_dir(cfg),
                &macos::update_results_dir(cfg),
                &cfg.binary_path(),
                MacOs::LAYOUT.service_user,
            ))
            .current_dir(cwd)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
    }

    /// The script runs only the allowed commands, from `/`, removes every
    /// request including odd names and dot files, and leaves the queue empty,
    /// which is what stops launchd starting it again. It runs against a
    /// stand-in `virtues` in a temp directory.
    #[test]
    fn the_updater_script_runs_only_the_allowed_commands_and_empties_the_queue() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = InstallConfig::at(&MacOs::LAYOUT, tmp.path().join("it's here"), tmp.path().join("state"));
        let queue = macos::update_queue_dir(&cfg);
        std::fs::create_dir_all(&queue).unwrap();
        let ran = tmp.path().join("ran");
        stand_in_virtues(&cfg, &ran);
        for name in ["upgrade", "auto-update", "upgrade; touch pwned", ".hidden", "reboot"] {
            std::fs::write(queue.join(name), "").unwrap();
        }
        std::fs::create_dir(queue.join("nested")).unwrap();

        assert!(run_updater(&cfg, tmp.path()).success());

        assert_eq!(std::fs::read_to_string(&ran).unwrap(), "auto-update /\nupgrade /\n");
        assert_eq!(std::fs::read_dir(&queue).unwrap().count(), 0, "the queue is empty");
        assert!(!tmp.path().join("pwned").exists());

        // One result per command, as JSON the server can read.
        let results = macos::update_results_dir(&cfg);
        let read = |verb: &str| -> serde_json::Value {
            serde_json::from_str(&std::fs::read_to_string(results.join(format!("{verb}.json"))).unwrap()).unwrap()
        };
        let upgrade = read("upgrade");
        assert_eq!(upgrade["verb"], "upgrade");
        assert_eq!(upgrade["exit_status"], 3);
        assert_eq!(upgrade["output"], "line one\n\"quoted\" \\ back slash ∴");
        assert!(upgrade["finished_at"].as_str().unwrap().ends_with('Z'));
        assert_eq!(read("auto-update")["exit_status"], 0);
        let mut names: Vec<String> =
            std::fs::read_dir(&results).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["auto-update.json", "upgrade.json"], "no temp files left");
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(results.join("upgrade.json")).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o640);
        let dir = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&results).unwrap().permissions());
        assert_eq!(dir & 0o777, 0o750);
    }

    /// A results folder swapped for a link gets no result, and the command
    /// still runs.
    #[test]
    fn the_updater_writes_no_result_through_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = InstallConfig::at(&MacOs::LAYOUT, tmp.path().join("prefix"), tmp.path().join("state"));
        let queue = macos::update_queue_dir(&cfg);
        std::fs::create_dir_all(&queue).unwrap();
        let ran = tmp.path().join("ran");
        stand_in_virtues(&cfg, &ran);
        std::fs::write(queue.join("prepare"), "").unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, macos::update_results_dir(&cfg)).unwrap();

        run_updater(&cfg, tmp.path());

        assert_eq!(std::fs::read_to_string(&ran).unwrap(), "prepare /\n");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing was written through the link");
    }

    /// The service account owns the state root, so it can swap the queue for
    /// a link to a folder only root may change. The updater must then remove
    /// and run nothing.
    #[test]
    fn the_updater_refuses_a_queue_that_is_a_link_to_another_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = InstallConfig::at(&MacOs::LAYOUT, tmp.path().join("prefix"), tmp.path().join("state"));
        let ran = tmp.path().join("ran");
        stand_in_virtues(&cfg, &ran);
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        for name in ["upgrade", "keep"] {
            std::fs::write(elsewhere.join(name), "").unwrap();
        }
        std::fs::create_dir_all(&cfg.data_dir).unwrap();
        std::os::unix::fs::symlink(&elsewhere, macos::update_queue_dir(&cfg)).unwrap();

        assert!(!run_updater(&cfg, tmp.path()).success());

        assert!(!ran.exists(), "nothing ran");
        assert!(elsewhere.join("upgrade").exists() && elsewhere.join("keep").exists(), "nothing was removed");
    }

    #[test]
    fn plists_render_as_apple_xml() {
        let keys = vec![
            ("Label", string("com.virtues.test")),
            ("ProgramArguments", strings(vec!["/a & b/<bin>".to_string()])),
            ("KeepAlive", Value::Bool(true)),
            ("ThrottleInterval", Value::Integer(5)),
            ("EnvironmentVariables", Value::Dict(vec![("A", string("1"))])),
        ];
        assert_eq!(
            render(&keys),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n\
             <dict>\n\
             \t<key>Label</key>\n\
             \t<string>com.virtues.test</string>\n\
             \t<key>ProgramArguments</key>\n\
             \t<array>\n\
             \t\t<string>/a &amp; b/&lt;bin&gt;</string>\n\
             \t</array>\n\
             \t<key>KeepAlive</key>\n\
             \t<true/>\n\
             \t<key>ThrottleInterval</key>\n\
             \t<integer>5</integer>\n\
             \t<key>EnvironmentVariables</key>\n\
             \t<dict>\n\
             \t\t<key>A</key>\n\
             \t\t<string>1</string>\n\
             \t</dict>\n\
             </dict>\n\
             </plist>\n"
        );
    }

    /// `plutil -lint` only reads the file it is given.
    #[cfg(target_os = "macos")]
    #[test]
    fn plutil_accepts_every_plist() {
        let tmp = tempfile::tempdir().unwrap();
        for daemon in daemons(&mac(), &InferenceMode::Bundled) {
            let file = tmp.path().join(format!("{}.plist", daemon.label));
            std::fs::write(&file, daemon.plist()).unwrap();
            let out = std::process::Command::new("/usr/bin/plutil").arg("-lint").arg(&file).output().unwrap();
            assert!(out.status.success(), "{}: {}", daemon.label, String::from_utf8_lossy(&out.stdout));
        }
    }
}
