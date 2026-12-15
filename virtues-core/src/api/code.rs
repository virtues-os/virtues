//! The `shell` tool: a bash command in the sandbox.
//!
//! This runs commands the model wrote at runtime, so it is the path most
//! exposed to prompt injection: the same turn can have read a third party's
//! email. On a server it runs in the sandbox ([`crate::sandbox`]): no
//! network, the server's data hidden, and memory, CPU, process, file-size and
//! time limits. On Linux that is a transient systemd unit with a throwaway
//! user; on a Mac, a Seatbelt profile around the service account.
//!
//! The command runs with `bash -c` and no stdin. Its working directory is the
//! run's workspace, and the pinned Python environment is first on `PATH`
//! (both in `api/code_env.rs`). Under systemd they are mounted at `/work` and
//! `/opt/py`; under Seatbelt the code sees their real paths. A skill's run
//! also gets its folder read-only (`/skill` under systemd). The shell has no
//! network, in chat and in a run. Everything else of the server's stays
//! hidden, other chats' workspaces included.
//!
//! ## Refusal vs. dev fallback
//!
//! In a release build we **refuse to run** when the sandbox's program
//! (systemd-run, or sandbox-exec on a Mac) is unavailable, rather than
//! silently dropping the sandbox. In a debug build without it (a dev
//! checkout, a Mac one included) we run the code directly: that's the
//! developer's own trusted machine.
//!
//! ## Deployment requirements
//!
//! - On Linux the box user needs passwordless `sudo` (the installer grants
//!   it) so that `sudo -n systemd-run` can create a system unit without a
//!   polkit agent. A Mac needs no root: `sandbox-exec` runs as the service
//!   account.
//! - The package environment builds itself on first use and needs the network
//!   once; until then a run gets the standard library and is told so. A Mac
//!   has Python only once the release ships it (`code_env::base_python`).

use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::time::{timeout, Duration};

use crate::api::code_env::{self, Workspace};
use crate::sandbox::{Backend, Bind, Running, Sandbox, Unit};

/// One `shell` call.
#[derive(Debug, Default)]
pub struct ShellRequest {
    /// Run with `bash -c`.
    pub command: String,
    /// Seconds, clamped to 5..=120.
    pub timeout: u32,
    /// A skill's folder, mounted read-only at `/skill`.
    pub folder: Option<PathBuf>,
}

/// What a `shell` call returns.
#[derive(Debug, Serialize)]
pub struct ShellResponse {
    /// Whether the command ran and exited 0
    pub success: bool,
    /// Standard output, head and tail kept past the cap
    pub stdout: String,
    /// Standard error, head and tail kept past the cap
    pub stderr: String,
    /// What went wrong, in one line, when `success` is false
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The process's exit code, when it exited rather than being killed
    pub exit_code: Option<i32>,
    /// Killed for running past the timeout
    pub timed_out: bool,
    /// Either stream was longer than the cap and lost its middle
    pub truncated: bool,
    /// Images the run wrote to `out/`, as workspace-relative paths
    pub images: Vec<String>,
    /// The pinned packages were there; false means standard library only
    pub packages_ready: bool,
    /// Execution time in milliseconds
    pub execution_time_ms: u64,
}

/// At most this many images come back from one run.
const MAX_IMAGES: usize = 8;

/// Per-exec memory ceiling. Enough for a large standard-library job, small
/// enough to leave the ML sidecars their share of the box.
const MEMORY_MAX: &str = "1G";

/// What a Python command gets on a server with no Python
/// (`code_env::base_python`).
const NO_PYTHON: &str = "This server has no Python yet, so python3 cannot run here. Commands without Python still run.";

/// The shortest time limit a command gets, in seconds. One in a test, so a
/// test of the limit waits one second for it.
const MIN_TIMEOUT_SECS: u32 = if cfg!(test) { 1 } else { 5 };

/// How long past its limit a command may run before [`run`]'s backstop stops
/// it, in seconds.
const BACKSTOP_SECS: u64 = if cfg!(test) { 1 } else { 10 };

/// Run a `shell` command.
///
/// Appliance (Linux): isolated in a transient `systemd-run` unit. Dev/CI (any
/// debug build, incl. macOS): run directly on the trusted developer machine.
pub async fn run_shell(request: ShellRequest, ws: &Workspace) -> ShellResponse {
    let start = Instant::now();
    let timeout_secs = request.timeout.clamp(MIN_TIMEOUT_SECS, 120);
    let env = code_env::ready_env();
    let packages_ready = env.is_some();

    let held = ws.bytes();
    if held > code_env::WORKSPACE_MAX_BYTES {
        return ShellResponse {
            error: Some(format!(
                "The workspace holds {} MB, over its {} MB limit. Delete files you no longer need (rm) in a small run first.",
                held / 1_000_000,
                code_env::WORKSPACE_MAX_BYTES / 1_000_000
            )),
            ..ShellResponse::failed(packages_ready, 0)
        };
    }

    if code_env::base_python().is_none() && request.command.contains("python") {
        return ShellResponse { error: Some(NO_PYTHON.to_string()), ..ShellResponse::failed(packages_ready, 0) };
    }

    let out_before = snapshot_out(ws);
    let unit = sandbox_unit(timeout_secs, &ws.dir, env.as_deref(), &request);
    let run = match unit.sandbox().and_then(|sb| sandboxed_command(&sb, env.as_deref(), &request).map(|c| (sb, c))) {
        Some((sb, cmd)) => run(cmd, timeout_secs, Some(sb)).await,
        // The sandbox's program is missing: refuse in a release build so model
        // code never runs unsandboxed; run directly only in debug (dev/CI).
        None if cfg!(debug_assertions) => {
            if cfg!(target_os = "linux") {
                tracing::warn!("systemd-run unavailable; running directly (debug build only)");
            }
            run(direct_command(ws, env.as_deref(), &request.command), timeout_secs, None).await
        }
        None => Err(format!(
            "the shell sandbox ({}) is unavailable; refusing to run unsandboxed",
            Backend::for_this_server().program()
        )),
    };

    let elapsed_ms = start.elapsed().as_millis() as u64;
    match run {
        Ok(r) => {
            // systemd's RuntimeMaxSec kills the unit and systemd-run just
            // exits non-zero, so a timeout is recognised by the clock.
            let timed_out = r.backstop_fired
                || r.stopped_at == Some(crate::sandbox::seatbelt::Stop::Time)
                || (!r.success && elapsed_ms + 500 >= timeout_secs as u64 * 1000);
            let stderr = r.stderr.render();
            // The last line of stderr is usually what went wrong: the
            // exception that ends a Python traceback, or a command's own
            // complaint. It rides in `error` so a
            // reader of the failure alone (the thinking block, the guard's
            // refusal) sees it; the full traceback is in `stderr` beside it.
            let error = if timed_out {
                Some(format!("The command timed out after {timeout_secs}s"))
            } else if r.stopped_at == Some(crate::sandbox::seatbelt::Stop::Memory) {
                Some(format!("The command was stopped at its {MEMORY_MAX} memory limit"))
            } else {
                (!r.success).then(|| {
                    stderr
                        .lines()
                        .rev()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .map(|l| format!("The command failed: {l}"))
                        .unwrap_or_else(|| match r.exit_code {
                            Some(code) => format!("The command exited with status {code}"),
                            None => "The command failed".to_string(),
                        })
                })
            };
            ShellResponse {
                success: r.success && !timed_out,
                stdout: r.stdout.render(),
                stderr,
                error,
                exit_code: r.exit_code,
                timed_out,
                truncated: r.stdout.dropped > 0 || r.stderr.dropped > 0,
                images: new_images(ws, &out_before),
                packages_ready,
                execution_time_ms: elapsed_ms,
            }
        }
        Err(e) => ShellResponse {
            error: Some(e),
            ..ShellResponse::failed(packages_ready, elapsed_ms)
        },
    }
}

impl ShellResponse {
    fn failed(packages_ready: bool, execution_time_ms: u64) -> Self {
        Self {
            success: false,
            stdout: String::new(),
            stderr: String::new(),
            error: None,
            exit_code: None,
            timed_out: false,
            truncated: false,
            images: Vec::new(),
            packages_ready,
            execution_time_ms,
        }
    }
}

/// What `out/` holds before a run: each file's modified time and size.
type OutSnapshot = std::collections::HashMap<String, (Option<std::time::SystemTime>, u64)>;

fn snapshot_out(ws: &Workspace) -> OutSnapshot {
    let Ok(entries) = std::fs::read_dir(ws.out_dir()) else { return OutSnapshot::new() };
    entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((e.file_name().into_string().ok()?, (m.modified().ok(), m.len())))
        })
        .collect()
}

/// Images in `out/` this run wrote, as `out/<name>`: new, or changed since
/// the snapshot. One left from an earlier run is not this run's result.
fn new_images(ws: &Workspace, before: &OutSnapshot) -> Vec<String> {
    let mut names: Vec<String> = snapshot_out(ws)
        .into_iter()
        .filter(|(name, state)| image_type(name).is_some() && before.get(name) != Some(state))
        .map(|(name, _)| name)
        .collect();
    names.sort();
    names.truncate(MAX_IMAGES);
    names.into_iter().map(|n| format!("out/{n}")).collect()
}

/// The media type of an image file the chat can show, by extension.
pub fn image_type(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// `PATH` inside the unit: the pinned Python first, when it is ready.
const SANDBOX_PATH: &str = "/opt/py/bin:/usr/local/bin:/usr/bin:/bin";
const SANDBOX_PATH_WITHOUT_PACKAGES: &str = "/usr/local/bin:/usr/bin:/bin";

/// Where a bundled Python is seen inside the unit. Under Seatbelt, which
/// cannot move a path, the code sees it where it is.
const BUNDLED_PYTHON: &str = "/opt/python";

/// The sandboxed unit for one run: the workspace at `/work`, the package
/// environment read-only at `/opt/py`, a bundled Python read-only, and for
/// a skill its folder at `/skill`.
fn sandbox_unit(timeout_secs: u32, workspace: &Path, env: Option<&Path>, request: &ShellRequest) -> Unit {
    let mut binds = vec![Bind { host: workspace.to_path_buf(), inside: "/work".into(), writable: true }];
    if let Some(env) = env {
        binds.push(Bind { host: env.to_path_buf(), inside: "/opt/py".into(), writable: false });
    }
    if let Some(root) = code_env::bundled_python_root() {
        // The environment's interpreter is a link into it.
        binds.push(Bind { host: root, inside: BUNDLED_PYTHON.into(), writable: false });
    }
    if let Some(folder) = &request.folder {
        binds.push(Bind { host: folder.clone(), inside: "/skill".into(), writable: false });
    }
    Unit { timeout_secs, memory_max: MEMORY_MAX, working_directory: "/work", binds, ..Unit::default() }
}

/// `PATH` inside the sandbox: the pinned packages first when they are ready,
/// then a bundled Python, then the system's. Under Seatbelt `/usr/local/bin`
/// is left out: on a Mac it holds the person's own tools, which the profile
/// does not let the run read.
fn sandbox_path(sb: &Sandbox, env: Option<&Path>) -> String {
    let mut path = Vec::new();
    if env.is_some() {
        path.push(format!("{}/bin", sb.seen("/opt/py")));
    }
    if code_env::bundled_python_root().is_some() {
        path.push(format!("{}/bin", sb.seen(BUNDLED_PYTHON)));
    }
    match sb.backend() {
        Backend::Systemd if env.is_some() => return SANDBOX_PATH.to_string(),
        Backend::Systemd => return SANDBOX_PATH_WITHOUT_PACKAGES.to_string(),
        Backend::Seatbelt => path.push("/usr/bin:/bin".to_string()),
    }
    path.join(":")
}

/// The command that runs the request in the sandbox, or None when the
/// sandbox cannot build it.
fn sandboxed_command(sb: &Sandbox, env: Option<&Path>, request: &ShellRequest) -> Option<Command> {
    let argv = ["/bin/bash".to_string(), "-c".to_string(), request.command.clone()];
    let path = sandbox_path(sb, env);
    // Give libs a writable home inside the private /tmp.
    let home = sb.seen("/tmp");
    sb.command(
        &argv,
        &[
            ("PATH", &path),
            ("HOME", &home),
            ("TMPDIR", &home),
            ("MPLCONFIGDIR", &home),
            // No display: charts render to files.
            ("MPLBACKEND", "Agg"),
            // The pinned packages, not whatever a home directory would add.
            ("PYTHONNOUSERSITE", "1"),
        ],
    )
}

/// Run the command directly, unsandboxed. Developer machines only. It keeps
/// only the basics of the server's environment ([`KEPT_ENV`]), so
/// the box key and the database URL stay behind, as they do in the sandbox.
fn direct_command(ws: &Workspace, env: Option<&Path>, command: &str) -> Command {
    let mut cmd = Command::new("bash");
    cmd.args(["-c", command]);
    cmd.current_dir(&ws.dir);
    keep_only_basics(&mut cmd, &|name| std::env::var_os(name));
    cmd.env("MPLBACKEND", "Agg");
    let path = std::env::var("PATH").unwrap_or_default();
    match env {
        Some(env) => cmd.env("PATH", format!("{}:{path}", env.join("bin").display())),
        None => cmd.env("PATH", path),
    };
    cmd
}

/// What a command run outside the sandbox keeps of the server's own
/// environment. None of these holds a secret. The `virtues` CLI reads
/// `virtues.env` itself, so it works without the rest; `INSTALL_PREFIX` is how
/// it finds that file on an install outside `/usr/local`
/// (`install_manifest::manifest_path`).
const KEPT_ENV: &[&str] =
    &["HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TZ", "TMPDIR", "INSTALL_PREFIX"];

/// Clear `cmd`'s environment, then set each [`KEPT_ENV`] name that
/// `server_env` has. `server_env` reads the server's variables; a test passes
/// its own.
fn keep_only_basics(cmd: &mut Command, server_env: &dyn Fn(&str) -> Option<OsString>) {
    cmd.env_clear();
    for name in KEPT_ENV {
        if let Some(value) = server_env(name) {
            cmd.env(name, value);
        }
    }
}

/// Kept from the start and from the end of each stream. The end is where the
/// error usually is; the start is where the header that explains it usually is.
const HEAD_BYTES: usize = 12 * 1024;
const TAIL_BYTES: usize = 12 * 1024;

#[derive(Default)]
struct Captured {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    dropped: usize,
}

impl Captured {
    fn render(&self) -> String {
        let mut s = String::from_utf8_lossy(&self.head).into_owned();
        if self.dropped > 0 {
            s.push_str(&format!("\n… {} bytes omitted …\n", self.dropped));
        }
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        s.push_str(&String::from_utf8_lossy(&tail));
        s
    }
}

/// Read a stream to its end, keeping its first and last bytes. Reading to the
/// end even past the cap matters: a full pipe blocks the writer, and a command
/// blocked on its own output never exits.
async fn read_capped(mut r: impl AsyncRead + Unpin) -> Captured {
    let mut c = Captured::default();
    let mut buf = [0u8; 8192];
    loop {
        let n = match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let mut chunk = &buf[..n];
        if c.head.len() < HEAD_BYTES {
            let take = chunk.len().min(HEAD_BYTES - c.head.len());
            c.head.extend_from_slice(&chunk[..take]);
            chunk = &chunk[take..];
        }
        for &b in chunk {
            if c.tail.len() == TAIL_BYTES {
                c.tail.pop_front();
                c.dropped += 1;
            }
            c.tail.push_back(b);
        }
    }
    c
}

struct Run {
    stdout: Captured,
    stderr: Captured,
    success: bool,
    exit_code: Option<i32>,
    backstop_fired: bool,
    /// The Seatbelt watchdog's reason for stopping the run, if it did.
    stopped_at: Option<crate::sandbox::seatbelt::Stop>,
}

/// Spawn with no stdin, and read both streams to their end with their head
/// and tail kept — reading past the cap so a chatty program never blocks on a
/// full pipe. `sandbox` spawns it when it runs sandboxed.
async fn run(mut cmd: Command, timeout_secs: u32, sandbox: Option<Sandbox>) -> Result<Run, String> {
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true); // the backstop drops the future → kills the child

    let mut running = match sandbox {
        Some(sb) => sb.spawn(cmd),
        None => Running::direct(cmd),
    }
    .map_err(|e| format!("failed to start the command: {e}"))?;
    let child = &mut running.child;

    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let collect = async {
        let (out, err) = tokio::join!(read_capped(stdout), read_capped(stderr));
        let status = child.wait().await;
        (out, err, status)
    };

    // systemd's RuntimeMaxSec and the Seatbelt watchdog enforce the limit in
    // the sandbox; this is the timeout for a direct run and a backstop for a
    // run that hangs.
    let backstop = Duration::from_secs(timeout_secs as u64 + BACKSTOP_SECS);
    let result = timeout(backstop, collect).await;
    let stopped_at = running.stopped_at();
    match result {
        Ok((out, err, Ok(status))) => Ok(Run {
            stdout: out,
            stderr: err,
            success: status.success(),
            exit_code: status.code(),
            backstop_fired: false,
            stopped_at,
        }),
        Ok((_, _, Err(e))) => Err(format!("process error: {e}")),
        Err(_) => Ok(Run {
            stdout: Captured::default(),
            stderr: Captured::default(),
            success: false,
            exit_code: None,
            backstop_fired: true,
            stopped_at,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(command: &str, timeout: u32) -> ShellRequest {
        ShellRequest { command: command.to_string(), timeout, ..Default::default() }
    }

    async fn run_shell(request: ShellRequest) -> ShellResponse {
        let ws = Workspace::temporary().unwrap();
        super::run_shell(request, &ws).await
    }

    /// Whether `r`, the result of a Python command, is the refusal of a
    /// server with no Python. A Linux build always answers false, so there
    /// the test goes on to check the run, and a refusal fails it. A Mac that
    /// runs a server has Python only when its release ships one. The tests
    /// also run on such a Mac, and there they check the refusal.
    fn refused_for_no_python(r: &ShellResponse) -> bool {
        if cfg!(target_os = "linux") || code_env::base_python().is_some() {
            return false;
        }
        assert!(!r.success, "{r:?}");
        assert_eq!(r.error.as_deref(), Some(NO_PYTHON));
        true
    }

    /// The boundary itself is pinned in `sandbox`; this pins what a shell
    /// run adds to it.
    #[test]
    fn a_shell_run_mounts_its_workspace_and_packages_and_has_no_way_out() {
        let props = sandbox_unit(30, Path::new("/ws"), Some(Path::new("/env")), &request("true", 30)).properties();
        for must in ["BindPaths=/ws:/work", "BindReadOnlyPaths=/env:/opt/py", "WorkingDirectory=/work", "MemoryMax=1G"] {
            assert!(props.iter().any(|p| p == must), "missing {must}");
        }
        assert!(props.iter().any(|p| p == "RestrictAddressFamilies=AF_UNIX"));
        // A mount at `/skill`, not the word: the hidden folders listed in the
        // properties include the skills folder itself.
        assert!(!props.iter().any(|p| p.ends_with(":/skill")), "only a skill's run has a folder");
    }

    /// A skill's run sees its folder at /skill, and has no way out.
    #[test]
    fn an_skills_shell_sees_its_folder_and_no_network() {
        let req = ShellRequest { command: "true".into(), timeout: 30, folder: Some("/skills/user/tides".into()) };
        let props = sandbox_unit(30, Path::new("/ws"), None, &req).properties();
        assert!(props.iter().any(|p| p == "BindReadOnlyPaths=/skills/user/tides:/skill"));
        assert!(!props.iter().any(|p| p.contains("egress")));
    }

    /// A direct run, as on a developer machine, keeps only the basics of the
    /// server's environment. The test process's own variables (cargo's among
    /// them) stand in for the server's.
    #[tokio::test]
    async fn a_direct_run_leaves_the_server_environment_behind() {
        let ws = Workspace::temporary().unwrap();
        let r = run(direct_command(&ws, None, "compgen -e"), 10, None).await.unwrap();
        assert!(r.success);
        // bash exports these itself.
        let from_bash = ["PWD", "OLDPWD", "SHLVL", "_"];
        for name in r.stdout.render().lines() {
            assert!(
                KEPT_ENV.contains(&name)
                    || ["PATH", "MPLBACKEND"].contains(&name)
                    || from_bash.contains(&name),
                "{name} came through from the server"
            );
        }
    }

    #[tokio::test]
    async fn runs_a_command_and_python_and_returns_stdout() {
        let r = run_shell(request("x=$((2 + 2)); echo \"Result: $x\"", 10)).await;
        assert!(r.success, "{r:?}");
        assert_eq!(r.stdout, "Result: 4\n");
        let r = run_shell(request("python3 - <<'EOF'\nx = 2 + 2\nprint(f'Result: {x}')\nEOF", 10)).await;
        if refused_for_no_python(&r) {
            return;
        }
        assert!(r.success, "{r:?}");
        assert_eq!(r.stdout, "Result: 4\n");
        assert_eq!(r.exit_code, Some(0));
    }

    #[tokio::test]
    async fn an_exception_is_the_error_and_the_traceback_is_kept() {
        let r = run_shell(request("python3 -c '1/0'", 10)).await;
        if !refused_for_no_python(&r) {
            assert!(!r.success);
            assert_eq!(r.error.as_deref(), Some("The command failed: ZeroDivisionError: division by zero"));
            assert!(r.stderr.contains("Traceback"));
            assert!(!r.timed_out);
        }
        let r = run_shell(request("exit 3", 10)).await;
        assert_eq!(r.error.as_deref(), Some("The command exited with status 3"));
    }

    #[tokio::test]
    async fn long_output_keeps_its_ends() {
        let r = run_shell(request("echo first; seq 1 200000; echo last", 30)).await;
        assert!(r.success);
        assert!(r.truncated);
        assert!(r.stdout.starts_with("first\n"));
        assert!(r.stdout.ends_with("last\n"));
        assert!(r.stdout.len() < 64 * 1024);
    }

    #[tokio::test]
    async fn a_timeout_says_so() {
        let r = run_shell(request("sleep 30", 1)).await;
        assert!(!r.success);
        assert!(r.timed_out);
        assert_eq!(r.error.as_deref(), Some("The command timed out after 1s"));
    }

    #[tokio::test]
    async fn the_workspace_carries_files_between_runs_and_images_come_back() {
        let ws = Workspace::temporary().unwrap();
        let first = super::run_shell(request("echo 41 > n.txt", 10), &ws).await;
        assert!(first.success, "{first:?}");
        let second =
            super::run_shell(request("echo $(( $(cat n.txt) + 1 )); echo '<svg/>' > out/plot.svg", 10), &ws).await;
        assert_eq!(second.stdout, "42\n");
        assert_eq!(second.images, vec!["out/plot.svg".to_string()]);
        let third = super::run_shell(request("echo again", 10), &ws).await;
        assert!(third.images.is_empty(), "an earlier run's image is not this run's");
    }
}
