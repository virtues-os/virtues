//! Installing the Virtues server on this Mac, for Setup's "This Mac, for now".
//!
//! The server is its own program with its own release. This module runs the
//! same install a person would type in a terminal,
//! `curl -sSL https://virtues.com/sh | sudo sh`, with `--from-app <login>`
//! passed through to the installer, and reports how it goes. macOS asks for
//! the person's password once, through its own administrator prompt
//! (`do shell script ... with administrator privileges`), so the app never
//! sees the password and never keeps root.
//!
//! `--from-app` tells the installer that no one is at a terminal: it never
//! prompts, adds `<login>` to the console group, skips `virtues init`, and
//! prints one line `VIRTUES_PAIR {json}` with a one-time pairing code when it
//! finishes. The page pairs with that code against `http://127.0.0.1:8000`,
//! as it pairs with any server.
//!
//! The install's output goes to a log file root makes in a folder of its
//! own under `/private/tmp`, and gives to this login with mode 0600. The app
//! only picks the folder's name ([`new_folder`]), so root never opens a path
//! this login could have put something at.
//! A thread reads the file as it grows and keeps what the page shows: the
//! installer's section titles (`∴ <Phase>`), the pairing line, and the last
//! error line. The page asks for that with `server_install_status`.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The install script for released servers, the same one the manual gives
/// for a terminal.
const RELEASED_SCRIPT_URL: &str = "https://virtues.com/sh";

/// The install script for early builds, the manual's line for the prerelease
/// channel.
const EARLY_SCRIPT_URL: &str = "https://virtues.com/sh-pre";

/// The script for a channel the page names. The page sends a name and never
/// an address, so root only ever downloads one of these two. No name means
/// released, which is what a page older than the choice asks for.
fn script_url(channel: Option<&str>) -> Result<&'static str, String> {
    match channel {
        None | Some("stable") => Ok(RELEASED_SCRIPT_URL),
        Some("prerelease") => Ok(EARLY_SCRIPT_URL),
        Some(_) => Err("The app doesn't know that kind of build. Nothing was installed.".into()),
    }
}

/// The whole environment of what root downloads and runs, the one `sudo`
/// would give a terminal install.
const CLEAN_ENV: &str = "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin HOME=/var/root";

/// The log's name inside root's folder.
const LOG_NAME: &str = "install.log";

/// The words in macOS's password prompt, under the app's name.
const PROMPT: &str = "Virtues needs your password to install its server on this Mac.";

/// How often the log is read while the install runs.
const TAIL_EVERY: Duration = Duration::from_millis(250);

/// The pairing line the installer prints when started with `--from-app`.
const PAIR_MARK: &str = "VIRTUES_PAIR ";

/// The installer's section title. `ui::section` prints the brand mark and the
/// phase; a terminal without UTF-8 gets the ASCII spelling.
const SECTION_MARKS: [&str; 2] = ["∴ ", ":. "];

/// The start of the installer's fatal line (`ui::die`, `✖`) and the install
/// script's (`die()` in `tools/bootstrap.sh`, `x`).
const DIE_MARKS: [&str; 2] = ["✖ ", "x  "];

/// What the page shows of an install.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct InstallStatus {
    pub state: InstallState,
    /// The installer's sections so far, oldest first. The last one is the one
    /// running while `state` is `running`.
    pub phases: Vec<String>,
    /// The one-time pairing code, once the server is installed and running.
    pub pair: Option<PairLine>,
    /// What went wrong, in a sentence, when `state` is `failed`.
    pub error: Option<String>,
    /// The installer's last lines, for "Show details": terminal codes
    /// stripped, the pairing line replaced so its code is not shown twice.
    pub log: Vec<String>,
}

/// How many of the installer's lines the status keeps.
const LOG_LINES: usize = 200;

/// Keep one line of the installer's output for "Show details".
fn keep_line(s: &mut InstallStatus, raw: &str) {
    let line = strip_ansi(raw);
    let line = line.trim_end();
    if line.trim().is_empty() {
        return;
    }
    let line = if line.trim_start().starts_with(PAIR_MARK) {
        "(the pairing code, used by this page)".to_string()
    } else {
        line.to_string()
    };
    s.log.push(line);
    if s.log.len() > LOG_LINES {
        let over = s.log.len() - LOG_LINES;
        s.log.drain(..over);
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum InstallState {
    #[default]
    Idle,
    Running,
    Done,
    Failed,
}

/// What `virtues pair --no-wait --json` prints, as the installer passes it on.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PairLine {
    pub code: String,
    #[serde(default)]
    pub addresses: Vec<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
}

fn status() -> &'static Mutex<InstallStatus> {
    static STATUS: OnceLock<Mutex<InstallStatus>> = OnceLock::new();
    STATUS.get_or_init(|| Mutex::new(InstallStatus::default()))
}

fn update(f: impl FnOnce(&mut InstallStatus)) {
    let mut s = status().lock().unwrap_or_else(|e| e.into_inner());
    f(&mut s);
}

/// Start installing the server on this Mac. Returns at once; the page follows
/// the install with [`server_install_status`]. A second call while one runs
/// is refused. `channel` is `stable` or `prerelease`, the server's own names
/// for released and early builds (`cli/channel.rs`).
#[tauri::command]
pub fn server_install_start(channel: Option<String>) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("The server installs from the app only on a Mac.".into());
    }
    let url = script_url(channel.as_deref())?;
    {
        let mut s = status().lock().unwrap_or_else(|e| e.into_inner());
        if s.state == InstallState::Running {
            return Err("An install is already running.".into());
        }
        *s = InstallStatus { state: InstallState::Running, ..Default::default() };
    }
    let fail = |error: String| {
        update(|s| {
            s.state = InstallState::Failed;
            s.error = Some(error);
        })
    };
    let login = match this_login() {
        Some(l) => l,
        None => {
            fail("The app couldn't tell which account you're signed in to on this Mac. Nothing was installed.".into());
            return Ok(());
        }
    };
    let Some(uid) = this_uid() else {
        fail("The app couldn't tell which account you're signed in to on this Mac. Nothing was installed.".into());
        return Ok(());
    };
    let folder = new_folder();
    thread::spawn(move || run(&login, uid, &folder, url));
    Ok(())
}

/// How the install is going.
#[tauri::command]
pub fn server_install_status() -> InstallStatus {
    status().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Run the install as root through macOS's administrator prompt, and follow
/// its log until it ends.
fn run(login: &str, uid: u32, folder: &Path, url: &str) {
    let script = shell_command(login, uid, folder, url);
    let log = &log_in(folder);
    // The prompt blocks `osascript` until the install ends, so the log is read
    // from another thread while it runs.
    let reading = Arc::new(AtomicBool::new(true));
    let tail = {
        let reading = reading.clone();
        let log = log.to_path_buf();
        thread::spawn(move || follow(&log, &reading))
    };
    // The command and the prompt go in as arguments, so neither needs quoting
    // for AppleScript.
    //
    // `osascript` starts with an empty environment, because macOS hands its
    // environment to the root shell, and a shell reads some of it before it
    // runs a single command of ours (`SHELLOPTS=xtrace` with a `PS4` that
    // holds a command, for one). Any process of this login can set the
    // app's environment.
    let out = Command::new("/usr/bin/osascript")
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .args([
            "-e",
            "on run argv",
            "-e",
            "do shell script (item 1 of argv) with administrator privileges with prompt (item 2 of argv)",
            "-e",
            "end run",
        ])
        .arg(&script)
        .arg(PROMPT)
        .output();
    reading.store(false, Ordering::SeqCst);
    let _ = tail.join();

    let out = match out {
        Ok(o) => o,
        Err(e) => {
            eprintln!("[server-install] osascript did not start: {e}");
            update(|s| {
                s.state = InstallState::Failed;
                s.error = Some("macOS didn't open its password prompt. Nothing was installed.".into());
            });
            return;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    update(|s| {
        if out.status.success() && s.pair.is_some() {
            s.state = InstallState::Done;
            return;
        }
        s.state = InstallState::Failed;
        if s.error.is_none() {
            s.error = Some(if canceled(&stderr) {
                "You closed the password prompt, so nothing was installed.".into()
            } else if out.status.success() {
                "The server installed, but it didn't print a pairing code. Run `virtues pair` in Terminal, then enter the address and code.".into()
            } else {
                eprintln!("[server-install] failed: {}", stderr.trim());
                "The install stopped before it finished. Try again, or run the install line in Terminal to see why.".into()
            });
        }
    });
    // The log stays where it is, in root's folder, for whoever needs to read
    // why an install stopped. macOS clears `/private/tmp` itself.
}

/// Read what the install appends to `log` until `reading` turns false, then
/// once more for what it wrote last.
fn follow(log: &Path, reading: &AtomicBool) {
    let mut at = 0u64;
    let mut partial = String::new();
    loop {
        let more = reading.load(Ordering::SeqCst);
        if let Ok(mut f) = std::fs::File::open(log) {
            if f.seek(SeekFrom::Start(at)).is_ok() {
                let mut buf = Vec::new();
                if let Ok(n) = f.read_to_end(&mut buf) {
                    at += n as u64;
                    partial.push_str(&String::from_utf8_lossy(&buf));
                    while let Some(end) = partial.find('\n') {
                        let line: String = partial.drain(..=end).collect();
                        let seen = read_line(&line);
                        update(|s| {
                            keep_line(s, &line);
                            apply(s, seen)
                        });
                    }
                }
            }
        }
        if !more {
            if !partial.is_empty() {
                let seen = read_line(&partial);
                update(|s| {
                    keep_line(s, &partial);
                    apply(s, seen)
                });
            }
            return;
        }
        thread::sleep(TAIL_EVERY);
    }
}

/// What one line of the install's output says.
#[derive(Debug, PartialEq)]
enum Seen {
    Phase(String),
    Pair(PairLine),
    Fatal(String),
    Nothing,
}

fn read_line(raw: &str) -> Seen {
    let line = strip_ansi(raw);
    let line = line.trim();
    if let Some(json) = line.strip_prefix(PAIR_MARK) {
        return match serde_json::from_str::<PairLine>(json.trim()) {
            Ok(p) if p.code.chars().filter(char::is_ascii_digit).count() == 6 => Seen::Pair(p),
            _ => Seen::Nothing,
        };
    }
    for mark in SECTION_MARKS {
        if let Some(phase) = line.strip_prefix(mark) {
            let phase = phase.trim();
            // The installer's last line, "∴ Install complete. ...", is a
            // sentence, not a section.
            if !phase.is_empty() && !phase.ends_with('.') && !phase.contains('…') {
                return match plain_phase(phase) {
                    Some(p) => Seen::Phase(p.to_string()),
                    None => Seen::Nothing,
                };
            }
        }
    }
    for mark in DIE_MARKS {
        if let Some(words) = line.strip_prefix(mark) {
            let words = words.trim();
            if !words.is_empty() {
                return Seen::Fatal(words.to_string());
            }
        }
    }
    Seen::Nothing
}

/// What the page says for one of the installer's sections (`flow.rs`). Done
/// is the pairing that follows, which the page shows itself. A section this
/// list doesn't know keeps the installer's own title.
fn plain_phase(section: &str) -> Option<&str> {
    Some(match section {
        "Pre-flight" => "Checking this Mac",
        "Inference" => "Setting up search",
        "System packages" => "Installing the database",
        "Virtues" => "Installing the server",
        "Verifying" => "Checking that the server runs",
        "Done" => return None,
        other => other,
    })
}

fn apply(s: &mut InstallStatus, seen: Seen) {
    match seen {
        Seen::Phase(p) => {
            if s.phases.last() != Some(&p) {
                s.phases.push(p);
            }
        }
        Seen::Pair(p) => s.pair = Some(p),
        Seen::Fatal(e) => s.error = Some(e),
        Seen::Nothing => {}
    }
}

/// Drop terminal color and cursor codes.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // Parameters, then one final byte in @..~.
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            continue;
        }
        if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// The shell command root runs: make a folder of its own, download the
/// install script into it, run it with `--from-app <login>`, and send
/// everything it prints to a log in that folder. The script goes to a file
/// first, so a failed download fails the install instead of running an empty
/// script.
///
/// macOS runs this shell with the environment of the `osascript` that asked
/// for it, which [`run`] starts empty. The command still takes nothing that
/// decides what root runs from its environment:
///
/// - Root makes `folder` itself, with `mkdir`, which fails when anything is
///   already at that name and never follows a link. `/private/tmp` lets only
///   a file's owner rename or remove it, so once the folder exists nobody
///   else can change what is in it. Everything root opens after that is
///   inside it. A bare `mktemp` would follow `TMPDIR` into this login's own
///   temporary folder, where this login could swap the file before root
///   runs it.
/// - The log is made inside the folder and then given to `uid` with mode
///   0600, so this login reads it and no other account does. The folder's
///   mode (0711) lets this login reach the file without listing the folder.
/// - The download and the script run under [`CLEAN_ENV`], so the login's
///   proxy and certificate variables and the install script's own overrides
///   (`VIRTUES_GITHUB_OWNER` and the rest) are gone, and `curl -q` skips
///   the login's `~/.curlrc`.
fn shell_command(login: &str, uid: u32, folder: &Path, url: &str) -> String {
    let folder = quote(&folder.display().to_string());
    format!(
        "d={folder}; /bin/mkdir -m 0711 \"$d\" || exit 1; \
         log=\"$d/{LOG_NAME}\"; f=\"$d/install.sh\"; \
         : > \"$log\" && /usr/sbin/chown {uid} \"$log\" && /bin/chmod 600 \"$log\" || exit 1; \
         {{ {clean} /usr/bin/curl -q -fsSL {url} -o \"$f\" && {clean} /bin/sh \"$f\" --from-app {login}; }} >>\"$log\" 2>&1; \
         s=$?; /bin/rm -f \"$f\"; exit $s",
        clean = CLEAN_ENV,
        url = quote(url),
        login = quote(login),
    )
}

/// Single-quote `s` for `/bin/sh`.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Whether `osascript` ended because the person closed the password prompt
/// (AppleScript error -128).
fn canceled(stderr: &str) -> bool {
    stderr.contains("-128") || stderr.to_ascii_lowercase().contains("user canceled")
}

/// This login's short name. macOS short names are letters, digits, `.`, `_`
/// and `-`; anything else is refused rather than passed to a root shell.
fn this_login() -> Option<String> {
    let name = std::env::var("USER").ok().filter(|u| !u.is_empty()).or_else(|| {
        let out = Command::new("/usr/bin/id").arg("-un").output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    })?;
    valid_login(&name).then_some(name)
}

fn valid_login(name: &str) -> bool {
    !name.is_empty()
        && name != "root"
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The name of the folder root will make for one install. Nothing is made
/// here. The name only has to be one nothing is at yet: when something is,
/// root's `mkdir` fails and nothing is installed.
fn new_folder() -> PathBuf {
    use std::hash::{BuildHasher, Hasher};
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    // A value another process can't guess ahead of time, so it can't hold
    // the name to stop installs. `RandomState` is seeded by the system.
    let salt = std::collections::hash_map::RandomState::new().build_hasher().finish();
    PathBuf::from(format!("/private/tmp/virtues-install-{}-{stamp}-{salt:016x}", std::process::id()))
}

/// The log root writes in `folder`.
fn log_in(folder: &Path) -> PathBuf {
    folder.join(LOG_NAME)
}

/// This login's uid, which root gives the log to.
fn this_uid() -> Option<u32> {
    let out = Command::new("/usr/bin/id").arg("-u").output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_title_is_a_phase_and_the_closing_sentence_is_not() {
        assert_eq!(read_line("  \u{1b}[1m∴\u{1b}[0m  Pre-flight\n"), Seen::Phase("Checking this Mac".into()));
        assert_eq!(read_line("  :.  Verifying\n"), Seen::Phase("Checking that the server runs".into()));
        assert_eq!(read_line("  ∴  Something new\n"), Seen::Phase("Something new".into()));
        assert_eq!(read_line("  ∴  Done\n"), Seen::Nothing);
        assert_eq!(read_line("∴ Install complete. Continuing to setup…\n"), Seen::Nothing);
    }

    #[test]
    fn the_pairing_line_needs_six_digits() {
        let ok = read_line("VIRTUES_PAIR {\"code\":\"123456\",\"addresses\":[\"http://192.168.1.20:8000\"],\"expires_at\":\"2026-11-23T10:05:00Z\"}\n");
        assert_eq!(
            ok,
            Seen::Pair(PairLine {
                code: "123456".into(),
                addresses: vec!["http://192.168.1.20:8000".into()],
                expires_at: Some("2026-11-23T10:05:00Z".into()),
            })
        );
        assert_eq!(read_line("VIRTUES_PAIR {\"code\":\"12\"}"), Seen::Nothing);
        assert_eq!(read_line("VIRTUES_PAIR not json"), Seen::Nothing);
    }

    #[test]
    fn a_fatal_line_is_kept_as_the_error() {
        assert_eq!(
            read_line("  \u{1b}[31m✖\u{1b}[0m  Virtues needs macOS 26.2 or later, and this Mac runs macOS 15.1.\n"),
            Seen::Fatal("Virtues needs macOS 26.2 or later, and this Mac runs macOS 15.1.".into())
        );
        assert_eq!(read_line("  x  must be run as root.\n"), Seen::Fatal("must be run as root.".into()));
    }

    #[test]
    fn details_keep_plain_lines_hide_the_code_and_stay_short() {
        let mut s = InstallStatus::default();
        keep_line(&mut s, "  \u{1b}[1m∴\u{1b}[0m  Pre-flight\n");
        keep_line(&mut s, "   \n");
        keep_line(&mut s, "VIRTUES_PAIR {\"code\":\"123456\"}\n");
        assert_eq!(s.log, ["  ∴  Pre-flight", "(the pairing code, used by this page)"]);
        assert!(!s.log.iter().any(|l| l.contains("123456")));
        for i in 0..(LOG_LINES + 5) {
            keep_line(&mut s, &format!("line {i}\n"));
        }
        assert_eq!(s.log.len(), LOG_LINES);
        assert_eq!(s.log.last().map(String::as_str), Some(format!("line {}", LOG_LINES + 4).as_str()));
    }

    #[test]
    fn a_phase_seen_twice_in_a_row_is_listed_once() {
        let mut s = InstallStatus::default();
        apply(&mut s, Seen::Phase("Installing".into()));
        apply(&mut s, Seen::Phase("Installing".into()));
        apply(&mut s, Seen::Phase("Verifying".into()));
        assert_eq!(s.phases, ["Installing", "Verifying"]);
    }

    #[test]
    fn the_root_command_quotes_what_it_is_given() {
        let cmd = shell_command("nick", 501, Path::new("/private/tmp/it's a folder"), RELEASED_SCRIPT_URL);
        assert!(cmd.starts_with("d='/private/tmp/it'\\''s a folder'; /bin/mkdir -m 0711 \"$d\" || exit 1;"));
        assert!(cmd.contains("--from-app 'nick'"));
        assert!(cmd.contains("/usr/sbin/chown 501 \"$log\" && /bin/chmod 600 \"$log\""));
        assert!(cmd.contains("; } >>\"$log\" 2>&1;"));
        assert!(cmd.contains("/usr/bin/curl -q -fsSL 'https://virtues.com/sh' -o \"$f\""));
        assert!(cmd.ends_with("exit $s"));
    }

    #[test]
    fn a_channel_name_picks_one_of_two_scripts_and_nothing_else() {
        assert_eq!(script_url(None), Ok("https://virtues.com/sh"));
        assert_eq!(script_url(Some("stable")), Ok("https://virtues.com/sh"));
        assert_eq!(script_url(Some("prerelease")), Ok("https://virtues.com/sh-pre"));
        assert!(script_url(Some("https://example.com/sh")).is_err());
        assert!(script_url(Some("")).is_err());
        let cmd = shell_command("nick", 501, Path::new("/private/tmp/virtues-install-1"), EARLY_SCRIPT_URL);
        assert!(cmd.contains("/usr/bin/curl -q -fsSL 'https://virtues.com/sh-pre' -o \"$f\""));
    }

    #[test]
    fn the_root_command_takes_nothing_from_the_apps_environment() {
        let cmd = shell_command("nick", 501, Path::new("/private/tmp/virtues-install-1"), RELEASED_SCRIPT_URL);
        // Root makes the folder, and everything it opens is inside it.
        assert!(cmd.contains("/bin/mkdir -m 0711 \"$d\" || exit 1;"));
        assert!(cmd.contains("log=\"$d/install.log\"; f=\"$d/install.sh\";"));
        assert!(!cmd.contains("mktemp"));
        assert!(!cmd.contains("exec 3>>"));
        // Both the download and the script start from an empty environment.
        let clean = "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin HOME=/var/root";
        assert!(cmd.contains(&format!("{clean} /usr/bin/curl -q ")));
        assert!(cmd.contains(&format!("{clean} /bin/sh \"$f\" --from-app 'nick'")));
    }

    #[test]
    fn each_install_gets_a_folder_name_of_its_own_under_private_tmp() {
        let (a, b) = (new_folder(), new_folder());
        assert_ne!(a, b);
        assert_eq!(a.parent(), Some(Path::new("/private/tmp")));
        assert_eq!(log_in(&a), a.join("install.log"));
        assert!(!a.exists(), "the app makes nothing; root does");
    }

    #[test]
    fn only_a_plain_short_name_reaches_the_root_shell() {
        assert!(valid_login("nick"));
        assert!(valid_login("david.okafor"));
        assert!(!valid_login("root"));
        assert!(!valid_login("-rf"));
        assert!(!valid_login("nick; rm"));
        assert!(!valid_login("nick'"));
        assert!(!valid_login(""));
    }

    #[test]
    fn closing_the_prompt_reads_as_canceled() {
        assert!(canceled("execution error: User canceled. (-128)"));
        assert!(!canceled("execution error: curl: (6) Could not resolve host (1)"));
    }
}
