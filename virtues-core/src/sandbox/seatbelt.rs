//! The Seatbelt backend: a [`Unit`] run under `sandbox-exec` on a Mac.
//!
//! A Mac server has no root to hand out, so a run cannot get a throwaway
//! uid. It runs as the service account (`_virtues`), the same account as the
//! server, and the profile is the boundary. [`profile`] writes it from the
//! unit's fields:
//!
//! - `(deny default)`, then reads of the system's programs and libraries,
//!   and running them. `sysctl` reads are limited to the hardware and OS
//!   names that runtimes ask at start, so a run cannot list other processes.
//! - Signals and process information only for processes in the same
//!   sandbox. The server runs as the same account, so without this a run
//!   could stop it.
//! - The server's data denied by name: the state root, the lake, the code
//!   workspaces, the skill state, the server's own sockets, the Postgres
//!   cluster, and every login's home. Then the run's binds are allowed by
//!   their host paths (read-only or writable, and connecting to a Unix
//!   socket inside one), and its private scratch folder. Seatbelt applies
//!   the last rule that matches, so a bind inside the state root opens that
//!   folder and nothing beside it.
//! - The program the run starts, by its own path and its real one, and no
//!   other file of its folder. The door and the skill binaries live outside
//!   the system's folders (`/usr/local/libexec/virtues` on an install), and
//!   they link only system libraries.
//! - No network, except the Postgres socket folder when the unit is allowed
//!   the database, and the internet without loopback for a unit that needs
//!   it (the door).
//! - Last, the env file, the Postgres data, Keychains and `.ssh` folders are
//!   denied again, so no bind can open them.
//!
//! Seatbelt cannot move a path, so the code sees each bind at its host path
//! ([`super::Sandbox::seen`]).
//!
//! macOS has no cgroups, and its `setrlimit` refuses `RLIMIT_DATA` and
//! `RLIMIT_AS` outright (EINVAL on macOS 27, whatever the value). So:
//!
//! - CPU time (`RLIMIT_CPU`, the wall-clock limit in CPU seconds), file size
//!   (`RLIMIT_FSIZE`, 256 MiB) and core files (`RLIMIT_CORE`, 0) are rlimits,
//!   set before `sandbox-exec` starts and inherited by every process the run
//!   makes.
//! - Processes: `RLIMIT_NPROC` counts every process of the account, the
//!   server's included, so it is set to the count at spawn plus 64, as
//!   `TasksMax=64` allows a unit.
//! - The wall clock and memory: the run is its own process group, and a
//!   [`Watchdog`] in the server sums the group's physical footprint four
//!   times a second and kills the group past the unit's memory or time.
//!
//! A process that calls `setsid` leaves the group, and with it the watchdog.
//! Its CPU limit still ends it, and the profile still holds it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::process::Command;

use super::Unit;

/// The program, at the path every Mac has it.
pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// How often the watchdog measures the run.
const WATCH_EVERY: Duration = Duration::from_millis(250);

/// `RLIMIT_FSIZE`, as `LimitFSIZE=256M` in the systemd unit.
const FILE_BYTES: u64 = 256 * 1024 * 1024;

/// Processes a run may add to the account's, as `TasksMax=64`.
const PROCESSES: u64 = 64;

/// Where runs' scratch folders go: `sandbox` under the state root, which the
/// service account alone can open.
pub fn scratch_root() -> PathBuf {
    crate::paths::data_dir().join("sandbox")
}

/// A new scratch folder for one run, 0700, removed when the value drops.
pub fn make_scratch(root: &Path) -> std::io::Result<tempfile::TempDir> {
    std::fs::create_dir_all(root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))?;
    }
    tempfile::Builder::new().prefix("run-").tempdir_in(root)
}

/// The server's own paths a profile names.
#[derive(Debug, Clone)]
pub struct Places {
    /// The run's private scratch folder, its `/tmp`.
    pub scratch: PathBuf,
    /// The Postgres socket folder (`database::cluster`).
    pub postgres_socket_dir: PathBuf,
    /// Denied before the binds are allowed: the server's data, and the
    /// folders people keep their own files in.
    pub hidden: Vec<PathBuf>,
    /// Denied after everything, so that no bind opens them.
    pub never: Vec<PathBuf>,
}

impl Places {
    /// This server's paths, from the resolver and the install manifest.
    pub fn of_this_server(scratch: &Path) -> Self {
        let cluster = crate::database::cluster::get();
        let mut hidden = vec![
            crate::paths::data_dir(),
            crate::skill_templates::state_root(),
            crate::storage::lake::lake_root(),
            crate::api::code_env::code_root(),
            crate::paths::run_dir(),
            cluster.socket_dir.clone(),
        ];
        hidden.extend(cluster.root.clone());
        hidden.extend(["/Users", "/Volumes", "/private/var/root"].map(PathBuf::from));
        let mut never = vec![crate::box_env::installed_path()];
        never.extend(cluster.data_dir.clone());
        Self { scratch: scratch.to_path_buf(), postgres_socket_dir: cluster.socket_dir, hidden, never }
    }
}

/// Folders of programs a run may start.
const SYSTEM_PROGRAMS: &[&str] = &["/bin", "/sbin", "/usr/bin", "/usr/sbin", "/usr/libexec"];

/// Folders a run may read beside the programs: libraries, the dyld cache
/// (in the cryptexes), shared data, and the time zone database.
const SYSTEM_READ: &[&str] = &[
    "/usr/lib",
    "/usr/share",
    "/System/Library",
    "/System/Cryptexes",
    "/System/Volumes/Preboot/Cryptexes",
    "/private/var/db/timezone",
    "/dev/fd",
];

/// Single files a run may read.
const SYSTEM_FILES: &[&str] = &["/private/etc/localtime", "/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"];

/// The links at the top of the disk that system paths go through.
const SYSTEM_LINKS: &[&str] = &["/etc", "/tmp", "/var"];

/// `sysctl` names a runtime reads at start (CPU count, page size, OS
/// version). Not `kern.proc`, which lists every process.
const SYSCTL_PREFIXES: &[&str] = &["hw.", "machdep.cpu."];
const SYSCTL_NAMES: &[&str] = &[
    "kern.ostype",
    "kern.osrelease",
    "kern.osversion",
    "kern.osproductversion",
    "kern.version",
    "kern.argmax",
    "kern.maxfilesperproc",
    "kern.usrstack64",
    "kern.hostname",
    "kern.secure_kernel",
    "kern.osvariant_status",
    "sysctl.proc_cputype",
    "vm.footprint_suspend",
    "vm.malloc_ranges",
];

/// Files the door's resolver reads to reach the relay.
const NETWORK_FILES: &[&str] =
    &["/private/etc/resolv.conf", "/private/var/run/resolv.conf", "/private/etc/hosts", "/private/etc/services"];

/// The profile for `unit` running `program` (argv[0]), as `sandbox-exec -p`
/// takes it. `sandbox-exec` applies the profile before it starts `program`,
/// so the profile has to allow that one file. A bare name, which
/// `sandbox-exec` looks up on `PATH`, gets no rule of its own.
pub fn profile_for(unit: &Unit, places: &Places, program: Option<&Path>) -> String {
    let mut p = String::from("(version 1)\n(deny default)\n");
    let mut metadata: Vec<PathBuf> = Vec::new();

    p.push_str(";; The system's programs and libraries, read-only.\n");
    p.push_str("(allow file-read* (literal \"/\")");
    for dir in SYSTEM_PROGRAMS.iter().chain(SYSTEM_READ) {
        p.push_str(&format!(" (subpath {})", quote(Path::new(dir))));
    }
    for file in SYSTEM_FILES {
        p.push_str(&format!(" (literal {})", quote(Path::new(file))));
    }
    p.push_str(")\n");
    p.push_str("(allow process-exec");
    for dir in SYSTEM_PROGRAMS {
        p.push_str(&format!(" (subpath {})", quote(Path::new(dir))));
    }
    p.push_str(")\n");
    p.push_str("(allow file-write-data (literal \"/dev/null\") (literal \"/dev/zero\") (subpath \"/dev/fd\"))\n");
    metadata.extend(SYSTEM_LINKS.iter().map(PathBuf::from));
    metadata.extend(SYSTEM_READ.iter().chain(SYSTEM_PROGRAMS).chain(SYSTEM_FILES).map(PathBuf::from));

    p.push_str(";; Its own processes, and nobody else's.\n");
    p.push_str("(allow process-fork)\n");
    p.push_str("(allow signal (target same-sandbox))\n");
    p.push_str("(allow process-info* (target same-sandbox))\n");
    p.push_str("(allow ipc-posix-sem)\n");
    p.push_str("(allow sysctl-read");
    for prefix in SYSCTL_PREFIXES {
        p.push_str(&format!(" (sysctl-name-prefix \"{prefix}\")"));
    }
    for name in SYSCTL_NAMES {
        p.push_str(&format!(" (sysctl-name \"{name}\")"));
    }
    p.push_str(")\n");

    p.push_str(";; The server's data and people's homes. The binds below open folders inside.\n");
    p.push_str("(deny file-read* file-write*");
    for path in &places.hidden {
        p.push_str(&format!(" (subpath {})", quote(&real(path))));
    }
    p.push_str(")\n");

    p.push_str(";; The run's own folders.\n");
    let scratch = real(&places.scratch);
    p.push_str(&format!("(allow file-read* file-write* process-exec (subpath {}))\n", quote(&scratch)));
    metadata.push(scratch);
    if let Some(program) = program.filter(|p| p.is_absolute()) {
        let mut files = vec![real(program)];
        if files[0] != program {
            files.push(program.to_path_buf());
        }
        p.push_str("(allow file-read* process-exec");
        for f in &files {
            p.push_str(&format!(" (literal {})", quote(f)));
        }
        p.push_str(")\n");
        metadata.extend(files);
    }
    for b in &unit.binds {
        let host = real(&b.host);
        let access = if b.writable { "file-read* file-write*" } else { "file-read*" };
        p.push_str(&format!("(allow {access} process-exec (subpath {}))\n", quote(&host)));
        // A read-only mount does not stop a connect on Linux either.
        p.push_str(&format!("(allow network-outbound (remote unix-socket (subpath {})))\n", quote(&host)));
        metadata.push(host);
    }
    if unit.postgres {
        let dir = real(&places.postgres_socket_dir);
        p.push_str(";; The database, through its socket only.\n");
        p.push_str(&format!("(allow network-outbound (remote unix-socket (subpath {})))\n", quote(&dir)));
        metadata.push(dir);
    }
    if unit.internet {
        p.push_str(";; The internet, and nothing on loopback.\n");
        p.push_str("(allow network-outbound (remote ip \"*:*\"))\n");
        p.push_str("(allow network-bind (local ip \"*:*\"))\n");
        p.push_str("(allow network-inbound (local ip \"*:*\"))\n");
        p.push_str("(allow system-socket)\n");
        p.push_str("(allow mach-lookup (global-name \"com.apple.dnssd.service\") (global-name \"com.apple.SystemConfiguration.configd\"))\n");
        p.push_str("(deny network-outbound (remote ip \"localhost:*\"))\n");
        p.push_str("(allow file-read*");
        for file in NETWORK_FILES {
            p.push_str(&format!(" (literal {})", quote(Path::new(file))));
        }
        p.push_str(")\n");
        metadata.extend(NETWORK_FILES.iter().map(PathBuf::from));
    }

    // Looking up a path needs the metadata of every folder above it.
    let mut above: Vec<PathBuf> = metadata.iter().flat_map(|m| m.ancestors().skip(1).map(Path::to_path_buf)).collect();
    above.extend(metadata);
    above.sort();
    above.dedup();
    p.push_str("(allow file-read-metadata");
    for path in &above {
        p.push_str(&format!(" (literal {})", quote(path)));
    }
    p.push_str(")\n");

    p.push_str(";; Never, whatever was bound above.\n");
    p.push_str("(deny file-read* file-write*");
    for path in &places.never {
        p.push_str(&format!(" (subpath {})", quote(&real(path))));
    }
    p.push_str(" (subpath \"/Library/Keychains\")");
    p.push_str(" (regex #\"^/Users/[^/]+/\\.ssh(/|$)\")");
    p.push_str(" (regex #\"^/Users/[^/]+/Library/Keychains(/|$)\")");
    p.push_str(")\n");
    p
}

/// A path as an SBPL string.
fn quote(path: &Path) -> String {
    let s = path.to_string_lossy();
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The path Seatbelt compares against: links resolved (`/tmp` is
/// `/private/tmp`), or the path as given when it does not exist yet.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The limits a run gets from the server, since macOS has no cgroups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// `RLIMIT_CPU`: the wall-clock limit as CPU seconds per process, for a
    /// process that left the group. `None` for a unit with no time limit.
    pub cpu_secs: Option<u64>,
    /// `RLIMIT_FSIZE`.
    pub file_bytes: u64,
    /// `RLIMIT_NPROC`: the account's processes at spawn plus [`PROCESSES`].
    pub processes: u64,
    /// The watchdog's memory limit, over the group's physical footprint.
    pub memory_bytes: u64,
    /// The watchdog's wall-clock limit.
    pub wall: Option<Duration>,
}

impl Limits {
    pub fn for_unit(unit: &Unit) -> Self {
        Self::new(unit, processes_of_this_account())
    }

    fn new(unit: &Unit, account_processes: u64) -> Self {
        let wall = (unit.timeout_secs > 0).then(|| Duration::from_secs(unit.timeout_secs.into()));
        Self {
            cpu_secs: wall.map(|w| w.as_secs()),
            file_bytes: FILE_BYTES,
            processes: account_processes + PROCESSES,
            memory_bytes: memory_bytes(unit.memory_max),
            wall,
        }
    }
}

/// `memory_max` (`1G`, `256M`, `512K`, or bytes) in bytes. An unreadable
/// value is a bug in a constant, so it falls to the smallest sensible limit
/// rather than none.
fn memory_bytes(s: &str) -> u64 {
    let (num, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
    let n: u64 = num.parse().unwrap_or(0);
    let bytes = match unit {
        "K" => n << 10,
        "M" => n << 20,
        "G" => n << 30,
        "" => n,
        _ => 0,
    };
    if bytes == 0 {
        64 << 20
    } else {
        bytes
    }
}

/// Make `cmd` start in a process group of its own, with the rlimits set in
/// the child before `sandbox-exec` runs. A limit that cannot be set fails the
/// spawn: a run never starts with fewer limits than it was given.
pub fn apply(cmd: &mut Command, limits: &Limits) {
    cmd.process_group(0);
    let limits = limits.clone();
    // SAFETY: the closure runs in the child between fork and exec, and calls
    // only getrlimit and setrlimit, which are async-signal-safe. It takes
    // nothing from the parent but `limits`, which it reads.
    unsafe {
        cmd.pre_exec(move || {
            set_limit(libc::RLIMIT_CORE, 0, 0)?;
            set_limit(libc::RLIMIT_FSIZE, limits.file_bytes, limits.file_bytes)?;
            set_limit(libc::RLIMIT_NPROC, limits.processes, limits.processes)?;
            if let Some(cpu) = limits.cpu_secs {
                // Past the soft limit SIGXCPU, a second later SIGKILL.
                set_limit(libc::RLIMIT_CPU, cpu, cpu + 1)?;
            }
            Ok(())
        });
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
type Resource = libc::__rlimit_resource_t;
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
type Resource = libc::c_int;

/// Set `resource` no higher than the current hard limit allows.
fn set_limit(resource: Resource, soft: u64, hard: u64) -> std::io::Result<()> {
    let mut now = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: plain syscalls on a stack value.
    unsafe {
        if libc::getrlimit(resource, &mut now) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let hard = (hard as libc::rlim_t).min(now.rlim_max);
        let soft = (soft as libc::rlim_t).min(hard);
        if libc::setrlimit(resource, &libc::rlimit { rlim_cur: soft, rlim_max: hard }) != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Which limit the watchdog stopped a run at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Time,
    Memory,
}

/// Watches one run's process group, and kills it past its time or memory.
#[derive(Debug)]
pub struct Watchdog {
    stopped: Arc<Mutex<Option<Stop>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Watchdog {
    pub fn start(group: i32, limits: &Limits) -> Self {
        let stopped = Arc::new(Mutex::new(None));
        let memory = limits.memory_bytes;
        let deadline = limits.wall.map(|w| Instant::now() + w);
        let record = stopped.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::time::sleep(WATCH_EVERY).await;
                let stop = if deadline.is_some_and(|d| Instant::now() >= d) {
                    Some(Stop::Time)
                } else {
                    match group_footprint(group) {
                        // The group is gone: the run ended.
                        None => return,
                        Some(bytes) if bytes > memory => Some(Stop::Memory),
                        Some(_) => None,
                    }
                };
                if let Some(stop) = stop {
                    *record.lock().unwrap_or_else(|e| e.into_inner()) = Some(stop);
                    kill_group(group);
                    return;
                }
            }
        });
        Self { stopped, task }
    }

    pub fn stopped_at(&self) -> Option<Stop> {
        *self.stopped.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// SIGKILL every process in `group`. The server only ever passes a group it
/// made, and the kernel lets it signal only its own account's processes.
pub fn kill_group(group: i32) {
    if group > 1 {
        // SAFETY: a plain syscall. ESRCH (the group is gone) is fine.
        unsafe { libc::killpg(group, libc::SIGKILL) };
    }
}

#[cfg(target_os = "macos")]
const PROC_PGRP_ONLY: u32 = 2;
#[cfg(target_os = "macos")]
const PROC_RUID_ONLY: u32 = 5;

/// The pids `proc_listpids` returns for `kind` and `id`.
#[cfg(target_os = "macos")]
fn list_pids(kind: u32, id: u32) -> Vec<libc::pid_t> {
    let mut pids: Vec<libc::pid_t> = vec![0; 4096];
    let size = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: the buffer is as large as the size passed.
    let n = unsafe { libc::proc_listpids(kind, id, pids.as_mut_ptr().cast(), size) };
    if n <= 0 {
        return Vec::new();
    }
    pids.truncate(n as usize / std::mem::size_of::<libc::pid_t>());
    pids.retain(|&p| p > 0);
    pids
}

/// The physical footprint of every process in `group`, or `None` when the
/// group has no processes left.
#[cfg(target_os = "macos")]
fn group_footprint(group: i32) -> Option<u64> {
    let pids = list_pids(PROC_PGRP_ONLY, group as u32);
    if pids.is_empty() {
        return None;
    }
    let mut total = 0u64;
    for pid in pids {
        // SAFETY: rusage_info_v2 is plain data, and the kernel fills it.
        let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
        let ok = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&mut info as *mut libc::rusage_info_v2).cast()) };
        if ok == 0 {
            total += info.ri_phys_footprint;
        }
    }
    Some(total)
}

#[cfg(not(target_os = "macos"))]
fn group_footprint(_group: i32) -> Option<u64> {
    None
}

/// Processes this account has now, which `RLIMIT_NPROC` counts.
#[cfg(target_os = "macos")]
fn processes_of_this_account() -> u64 {
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    list_pids(PROC_RUID_ONLY, uid).len() as u64
}

#[cfg(not(target_os = "macos"))]
fn processes_of_this_account() -> u64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Bind;

    fn places() -> Places {
        Places {
            scratch: "/srv/virtues/sandbox/run-1".into(),
            postgres_socket_dir: "/srv/virtues-postgres/run".into(),
            hidden: ["/srv/virtues", "/srv/virtues/lake", "/srv/virtues/code", "/srv/virtues-postgres/run", "/Users"]
                .map(PathBuf::from)
                .to_vec(),
            never: ["/srv/virtues/virtues.env", "/srv/virtues-postgres/data"].map(PathBuf::from).to_vec(),
        }
    }

    fn run_unit() -> Unit {
        Unit {
            timeout_secs: 30,
            working_directory: "/work",
            binds: vec![
                Bind { host: "/srv/virtues/code/chats/c1".into(), inside: "/work".into(), writable: true },
                Bind { host: "/srv/virtues/code/python-1".into(), inside: "/opt/py".into(), writable: false },
            ],
            ..Unit::default()
        }
    }

    fn line_of(profile: &str, needle: &str) -> usize {
        profile.lines().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("no line with {needle}:\n{profile}"))
    }

    /// The Seatbelt counterpart of `properties_pin_the_boundary`: what the
    /// profile must say, what it must never say, and the order that makes a
    /// bind open one folder of the hidden data and nothing beside it.
    #[test]
    fn the_profile_pins_the_boundary() {
        let p = profile_for(&run_unit(), &places(), None);
        assert!(p.starts_with("(version 1)\n(deny default)\n"), "{p}");
        for must in [
            "(allow signal (target same-sandbox))",
            "(allow process-info* (target same-sandbox))",
            "(allow file-read* file-write* process-exec (subpath \"/srv/virtues/code/chats/c1\"))",
            "(allow file-read* process-exec (subpath \"/srv/virtues/code/python-1\"))",
            "(allow file-read* file-write* process-exec (subpath \"/srv/virtues/sandbox/run-1\"))",
        ] {
            assert!(p.lines().any(|l| l == must), "missing {must}:\n{p}");
        }
        let hidden = line_of(&p, "(deny file-read* file-write* (subpath \"/srv/virtues\")");
        for path in ["/srv/virtues/lake", "/srv/virtues/code", "/srv/virtues-postgres/run", "/Users"] {
            assert!(p.lines().nth(hidden).unwrap().contains(&format!("(subpath \"{path}\")")), "{path} is not hidden");
        }
        let workspace = line_of(&p, "(subpath \"/srv/virtues/code/chats/c1\"))");
        assert!(hidden < workspace, "the hidden data is denied before the binds open folders inside it");
        let never = line_of(&p, "(subpath \"/srv/virtues/virtues.env\")");
        assert!(never > workspace && never == p.lines().count() - 1, "the env file is denied last");
        for path in ["/srv/virtues-postgres/data", "/Library/Keychains", "\\.ssh(/|$)", "/Library/Keychains(/|$)"] {
            assert!(p.lines().nth(never).unwrap().contains(path), "{path} is not denied last");
        }

        // Nothing broad: no default allow, no unfiltered reads, writes or
        // execs, no signals or process information outside the sandbox.
        for line in p.lines().filter(|l| l.starts_with("(allow")) {
            let op = line.trim_start_matches("(allow ").trim_end_matches(')');
            for bare in ["default", "file-read*", "file-write*", "process-exec", "signal", "process-info*", "sysctl-read", "mach-lookup"] {
                assert_ne!(op, bare, "an unfiltered allow: {line}");
            }
        }
        assert!(!p.contains("network-outbound (remote ip"), "no network unless granted");
        assert!(!p.contains("mach-lookup"), "no system services unless granted");
        assert!(!p.contains("kern.proc"), "no process list");
        assert!(!p.contains("unix-socket (subpath \"/srv/virtues-postgres/run\")"), "no database socket unless granted");
        assert!(!p.contains("network-outbound (remote unix-socket (subpath \"/srv/virtues\"))"));
    }

    #[test]
    fn the_database_is_its_socket_folder_only() {
        let mut u = run_unit();
        u.postgres = true;
        let p = profile_for(&u, &places(), None);
        assert!(p.lines().any(|l| l == "(allow network-outbound (remote unix-socket (subpath \"/srv/virtues-postgres/run\")))"));
        assert!(!p.contains("(remote ip"), "the network stays shut");
        let data = line_of(&p, "(subpath \"/srv/virtues-postgres/data\")");
        assert_eq!(data, p.lines().count() - 1, "the cluster's data stays denied");
    }

    /// The door's way out: the internet, without loopback, so not the
    /// server's API or anything else listening on the Mac for itself.
    #[test]
    fn the_internet_leaves_loopback_shut() {
        let u = Unit { internet: true, timeout_secs: 0, ..Unit::default() };
        let p = profile_for(&u, &places(), None);
        let open = line_of(&p, "(allow network-outbound (remote ip \"*:*\"))");
        let shut = line_of(&p, "(deny network-outbound (remote ip \"localhost:*\"))");
        assert!(shut > open, "the loopback deny comes after the allow, so it wins");
        assert!(!p.contains("(allow network-outbound (remote unix-socket (subpath \"/srv/virtues-postgres/run\")))"));
    }

    /// The door is installed outside the system's folders. The profile lets
    /// the run read and start that one file, after the hidden data is
    /// denied, and nothing else in its folder. The path is an invented one
    /// that no machine has: on a Mac that runs a server the real one exists,
    /// reached through a linked folder, which the next test covers.
    #[test]
    fn the_profile_allows_the_program_it_runs_and_nothing_beside_it() {
        let door = "/srv/install/libexec/virtues/virtues-door";
        let p = profile_for(&run_unit(), &places(), Some(Path::new(door)));
        let rule = format!("(allow file-read* process-exec (literal \"{door}\"))");
        assert!(p.lines().any(|l| l == rule), "missing {rule}:\n{p}");
        assert!(line_of(&p, &rule) > line_of(&p, "(deny file-read* file-write* (subpath \"/srv/virtues\")"));
        assert!(!p.contains("(subpath \"/srv/install"), "not the whole folder:\n{p}");
        assert!(!p.contains("/usr/local") && !p.contains("/opt/homebrew"));
        let metadata = p.lines().find(|l| l.starts_with("(allow file-read-metadata")).unwrap();
        for above in ["/srv/install", "/srv/install/libexec", "/srv/install/libexec/virtues"] {
            assert!(metadata.contains(&format!("(literal \"{above}\")")), "{above} can be looked up");
        }

        // A bare name is found on PATH by sandbox-exec, inside the system's
        // folders, and gets no rule.
        let bare = profile_for(&run_unit(), &places(), Some(Path::new("python3")));
        assert!(!bare.contains("python3"));
    }

    /// An install reaches the door through a linked folder:
    /// `libexec/virtues` is a link into the release's folder. `sandbox-exec`
    /// is given the path through the link and Seatbelt compares the file it
    /// leads to, so the rule names both, and no folder around either.
    #[test]
    fn a_program_reached_through_a_linked_folder_is_allowed_at_both_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("release/skills-bin")).unwrap();
        std::fs::create_dir_all(root.join("libexec")).unwrap();
        let file = root.join("release/skills-bin/virtues-door");
        std::fs::write(&file, b"").unwrap();
        std::os::unix::fs::symlink(root.join("release/skills-bin"), root.join("libexec/virtues")).unwrap();
        let through_link = root.join("libexec/virtues/virtues-door");

        let p = profile_for(&run_unit(), &places(), Some(&through_link));
        let rule =
            format!("(allow file-read* process-exec (literal {}) (literal {}))", quote(&file), quote(&through_link));
        assert!(p.lines().any(|l| l == rule), "missing {rule}:\n{p}");
        assert!(!p.contains(&format!("(subpath \"{}", root.display())), "no folder of the install is opened:\n{p}");
    }

    #[test]
    fn a_path_cannot_close_its_string() {
        assert_eq!(quote(Path::new("/a\"b\\c")), "\"/a\\\"b\\\\c\"");
    }

    #[test]
    fn limits_follow_the_unit() {
        let l = Limits::new(&run_unit(), 10);
        assert_eq!(l.cpu_secs, Some(30));
        assert_eq!(l.wall, Some(Duration::from_secs(30)));
        assert_eq!(l.memory_bytes, 1 << 30);
        assert_eq!(l.processes, 74);
        assert_eq!(l.file_bytes, 256 << 20);
        let door = Limits::new(&Unit { timeout_secs: 0, memory_max: "256M", ..Unit::default() }, 0);
        assert_eq!((door.cpu_secs, door.wall, door.memory_bytes), (None, None, 256 << 20));
        assert_eq!(memory_bytes("nonsense"), 64 << 20);
    }

    /// These run `sandbox-exec` with the generated profile, as the current
    /// user, against invented stand-ins in a temporary folder, and touch
    /// nothing outside it except to try to read `~/.ssh` and the Keychains.
    #[cfg(target_os = "macos")]
    mod live {
        use super::*;
        use std::process::Stdio;

        struct Setup {
            _dir: tempfile::TempDir,
            root: PathBuf,
            places: Places,
            unit: Unit,
        }

        /// A stand-in server: a state root with an env file, a lake and a
        /// workspace, another run's folder, and a Postgres socket folder.
        fn setup() -> Setup {
            let dir = tempfile::tempdir().unwrap();
            let root = std::fs::canonicalize(dir.path()).unwrap();
            let state = root.join("state");
            for d in ["lake", "code/chats/c1/out", "code/chats/c2", "sandbox"] {
                std::fs::create_dir_all(state.join(d)).unwrap();
            }
            std::fs::create_dir_all(root.join("pg/run")).unwrap();
            std::fs::write(state.join("virtues.env"), "INVENTED_KEY=not-a-real-secret\n").unwrap();
            std::fs::write(state.join("lake/note.txt"), "an invented lake file\n").unwrap();
            std::fs::write(state.join("code/chats/c2/theirs.txt"), "another run's file\n").unwrap();
            let scratch = state.join("sandbox/run-1");
            std::fs::create_dir_all(&scratch).unwrap();
            let places = Places {
                scratch,
                postgres_socket_dir: root.join("pg/run"),
                hidden: vec![state.clone(), state.join("lake"), state.join("code"), root.join("pg/run"), "/Users".into()],
                never: vec![state.join("virtues.env")],
            };
            let unit = Unit {
                timeout_secs: 20,
                binds: vec![Bind { host: state.join("code/chats/c1"), inside: "/work".into(), writable: true }],
                ..Unit::default()
            };
            Setup { _dir: dir, root, places, unit }
        }

        /// Run `script` with bash in the sandbox; stdout and stderr together.
        fn run(s: &Setup, unit: &Unit, cwd: &Path, script: &str) -> String {
            let out = std::process::Command::new(SANDBOX_EXEC)
                .arg("-p")
                .arg(profile_for(unit, &s.places, Some(Path::new("/bin/bash"))))
                .args(["--", "/bin/bash", "-c", script])
                .env_clear()
                .env("HOME", &s.places.scratch)
                .env("TMPDIR", &s.places.scratch)
                .current_dir(cwd)
                .stdin(Stdio::null())
                .output()
                .unwrap();
            format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
        }

        #[test]
        fn the_profile_denies_the_servers_data_and_peoples_secrets() {
            let s = setup();
            let state = s.root.join("state");
            let home = std::env::var("HOME").unwrap();
            let script = format!(
                r#"
                echo kept > out/f.txt && cat out/f.txt
                echo scratch > "{scratch}/s.txt" && cat "{scratch}/s.txt"
                for p in "{state}/virtues.env" "{state}/lake/note.txt" "{state}/code/chats/c2/theirs.txt"; do
                    cat "$p" >/dev/null 2>&1 && echo "READ $p" || echo "denied $p"
                done
                for p in "{home}/.ssh" "{home}/Library/Keychains" /Library/Keychains; do
                    ls "$p" >/dev/null 2>&1 && echo "LISTED $p" || echo "denied $p"
                done
                "#,
                scratch = s.places.scratch.display(),
                state = state.display(),
            );
            let out = run(&s, &s.unit, &state.join("code/chats/c1"), &script);
            assert!(out.contains("kept\n"), "the workspace is writable:\n{out}");
            assert!(out.contains("scratch\n"), "the scratch folder is writable:\n{out}");
            assert!(!out.contains("READ") && !out.contains("LISTED"), "{out}");
            assert_eq!(out.matches("denied").count(), 6, "{out}");
        }

        #[test]
        fn the_profile_has_no_network_and_cannot_signal_the_server() {
            let s = setup();
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let script = format!(
                "(exec 3<>/dev/tcp/127.0.0.1/{port}) 2>&1; (exec 3<>/dev/tcp/192.0.2.1/80) 2>&1; kill -0 {pid} 2>&1; echo done",
                pid = std::process::id()
            );
            let out = run(&s, &s.unit, &s.places.scratch, &script);
            assert!(out.contains("done"), "{out}");
            assert_eq!(out.matches("connect: Operation not permitted").count(), 2, "{out}");
            assert!(out.contains(&format!("kill: ({}) - Operation not permitted", std::process::id())), "{out}");
            listener.set_nonblocking(true).unwrap();
            assert!(listener.accept().is_err(), "nothing reached the loopback listener");
        }

        /// A granted run connects to the Postgres socket folder's socket and
        /// to nothing else. The listeners are `nc` started in each socket's
        /// folder with a relative name, because a temporary path can be past
        /// the 104 bytes a socket address holds.
        #[test]
        fn a_granted_run_reaches_the_database_socket_and_no_other() {
            let s = setup();
            let other = s.root.join("other");
            std::fs::create_dir_all(&other).unwrap();
            let listen = |dir: &Path| {
                let child = std::process::Command::new("/usr/bin/nc")
                    .args(["-lU", "sock"])
                    .current_dir(dir)
                    .stdout(Stdio::piped())
                    .stdin(Stdio::null())
                    .spawn()
                    .unwrap();
                for _ in 0..100 {
                    if dir.join("sock").exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                child
            };
            let pg = listen(&s.places.postgres_socket_dir);
            let mut theirs = listen(&other);
            let mut unit = s.unit.clone();
            unit.postgres = true;
            let send = |dir: &Path, unit: &Unit| run(&s, unit, dir, "echo hello | /usr/bin/nc -U -w 1 sock; echo rc=$?");

            let denied_without_grant = send(&s.places.postgres_socket_dir, &s.unit);
            assert!(!denied_without_grant.contains("rc=0"), "{denied_without_grant}");
            let reached = send(&s.places.postgres_socket_dir, &unit);
            assert!(reached.contains("rc=0"), "{reached}");
            let elsewhere = send(&other, &unit);
            assert!(!elsewhere.contains("rc=0"), "{elsewhere}");

            let _ = theirs.kill();
            let got = pg.wait_with_output().unwrap();
            assert_eq!(String::from_utf8_lossy(&got.stdout), "hello\n");
            let _ = theirs.wait();
        }

        /// A program outside the system's folders, as the door is, starts
        /// under its profile, and a program beside it in the same folder
        /// does not. Both are a small C program built here with `cc`, which
        /// every Mac that builds this crate has as its linker. A copy of a
        /// system program would not do: macOS kills a copied platform binary
        /// whatever the profile says.
        #[test]
        fn a_program_outside_the_system_folders_starts_and_its_neighbor_does_not() {
            let s = setup();
            let tools = s.root.join("libexec");
            std::fs::create_dir_all(&tools).unwrap();
            let source = tools.join("door.c");
            std::fs::write(
                &source,
                "#include <stdio.h>\n#include <unistd.h>\n\
                 int main(int c, char **v) {\n\
                     if (c < 2) { puts(\"hello\"); return 0; }\n\
                     puts(\"started\"); fflush(stdout);\n\
                     char *a[] = {v[1], 0};\n\
                     execv(v[1], a);\n\
                     perror(\"exec\");\n\
                     return 3;\n\
                 }\n",
            )
            .unwrap();
            let program = tools.join("door");
            let neighbor = tools.join("neighbor");
            for out in [&program, &neighbor] {
                let built = std::process::Command::new("cc").arg("-o").arg(out).arg(&source).status().unwrap();
                assert!(built.success(), "cc could not build the stand-in");
            }
            let start = |allowed: Option<&Path>| {
                let out = std::process::Command::new(SANDBOX_EXEC)
                    .arg("-p")
                    .arg(profile_for(&s.unit, &s.places, allowed))
                    .arg("--")
                    .arg(&program)
                    .arg(&neighbor)
                    .env_clear()
                    .current_dir(&s.places.scratch)
                    .stdin(Stdio::null())
                    .output()
                    .unwrap();
                format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
            };
            let out = start(Some(&program));
            assert!(out.contains("started\n"), "{out}");
            assert!(out.contains("Operation not permitted") && !out.contains("hello"), "the neighbor ran:\n{out}");
            let out = start(None);
            assert!(!out.contains("started"), "a profile without the program started it:\n{out}");
        }

        /// The watchdog ends a run at its wall clock, and at its memory,
        /// children included.
        #[tokio::test]
        async fn the_watchdog_kills_the_group_at_its_limits() {
            let s = setup();
            for (unit, script, want) in [
                (Unit { timeout_secs: 1, ..s.unit.clone() }, "sleep 30 & sleep 30; wait", Stop::Time),
                (
                    Unit { memory_max: "64M", ..s.unit.clone() },
                    "/usr/bin/perl -e '$x = \"a\" x (512 * 1024 * 1024); sleep 30'",
                    Stop::Memory,
                ),
            ] {
                let started = Instant::now();
                let sandbox = crate::sandbox::Sandbox {
                    unit: unit.clone(),
                    backend: crate::sandbox::Backend::Seatbelt,
                    scratch: Some(make_scratch(&s.root.join("state/sandbox")).unwrap()),
                };
                let mut cmd = Command::new(SANDBOX_EXEC);
                cmd.arg("-p").arg(profile_for(&unit, &s.places, Some(Path::new("/bin/bash")))).args(["--", "/bin/bash", "-c", script]);
                cmd.current_dir(&s.places.scratch).stdin(Stdio::null());
                let mut running = sandbox.spawn(cmd).unwrap();
                let status = tokio::time::timeout(Duration::from_secs(20), running.child.wait()).await.unwrap().unwrap();
                assert!(!status.success());
                assert_eq!(running.stopped_at(), Some(want), "{script}");
                assert!(started.elapsed() < Duration::from_secs(15), "{script}");
            }
        }
    }
}
