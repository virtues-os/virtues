//! The sandbox: where code the box did not ship runs.
//!
//! Code written by a model or brought in by an import runs here, and so does
//! the door (`crate::door`). A [`Unit`] describes one run: its time limit,
//! memory, folders, network and database access. Two backends run it, chosen
//! from the install manifest's platform ([`Backend::for_this_server`]):
//! systemd on Linux, described below, and Seatbelt on a Mac
//! ([`seatbelt`]). Callers that may run on either go through
//! [`Unit::sandbox`].
//!
//! On Linux each run is a transient unit created with `sudo -n systemd-run`,
//! which gives:
//!
//! - `PrivateNetwork=yes`: no network. Only `AF_UNIX` is left as an address
//!   family, because asyncio and multiprocessing build socketpairs; the
//!   filesystem sockets the code could otherwise reach are hidden below:
//!   `/run` is an empty tmpfs, so D-Bus, avahi and the resolver's socket are
//!   gone, and only the Postgres socket (when allowed) and the run's egress
//!   socket are bound back in. A unit with an egress socket also gets `AF_INET` and
//!   `AF_INET6`, which reach only its own loopback, where [`bridge`] listens.
//! - `InaccessiblePaths` over the box's data: the lake, the state root,
//!   secrets, backups, and those sockets. `ProtectSystem=strict` alone makes
//!   them read-only, not unreadable.
//! - `ProtectProc=invisible` + `ProcSubset=pid`: no other process's command
//!   line.
//! - `MemoryMax` / `MemorySwapMax=0`, `TasksMax`, `CPUQuota`, `LimitFSIZE`:
//!   cgroup and rlimit limits, so a runaway kills the run, not the box.
//! - `RuntimeMaxSec`: a hard timeout enforced by systemd.
//! - `DynamicUser=yes`: a throwaway uid. This is what keeps the code off
//!   root: the unit is created through `sudo`, and a system unit with no user
//!   runs as uid 0. `properties_pin_the_boundary` holds it in place.
//! - `NoNewPrivileges`, `RestrictNamespaces`, `SystemCallFilter`: seccomp.
//! - No capabilities, no set-uid files, and the kernel's tunables, logs,
//!   modules, clock, cgroups and IPC out of reach.
//!
//! Folders the code needs are bind-mounted in from the host side, so the
//! hidden paths above do not hide them.
//!
//! The way out, when a run has one, is the proxy in [`crate::egress`] on a
//! Unix socket mounted at [`EGRESS_SOCKET`]. Ordinary clients cannot use a
//! Unix-socket proxy, so the unit starts the run under `virtues
//! sandbox-bridge` ([`bridge`]), which listens on the unit's loopback and
//! forwards to the socket, and sets `HTTPS_PROXY` to it.
//!
//! The box user needs passwordless `sudo` (the installer grants it) so that
//! `sudo -n systemd-run` can create a system unit without a polkit agent.

pub mod bridge;
pub mod seatbelt;

use std::path::{Path, PathBuf};

use tokio::process::{Child, Command};

use crate::install_manifest::Platform;

/// Where a unit sees its egress socket.
pub const EGRESS_SOCKET: &str = "/run/egress.sock";

/// The loopback port the bridge listens on inside the unit.
pub const BRIDGE_PORT: u16 = 3128;

/// A folder mounted into the unit.
#[derive(Debug, Clone)]
pub struct Bind {
    pub host: PathBuf,
    pub inside: String,
    pub writable: bool,
}

/// One sandboxed run's unit.
///
/// A bind's `inside` path is where systemd mounts it. Seatbelt cannot move a
/// path, so there the code sees the host path: callers ask
/// [`Sandbox::seen`] for the path to hand the code.
#[derive(Debug, Clone)]
pub struct Unit {
    /// The wall-clock limit. 0 means none, for a service such as the door.
    pub timeout_secs: u32,
    /// `MemoryMax`, such as `1G`.
    pub memory_max: &'static str,
    pub working_directory: &'static str,
    pub binds: Vec<Bind>,
    /// The host path of this run's egress proxy socket, when it has one.
    pub egress: Option<PathBuf>,
    /// Leave the Postgres socket reachable. Who the code logs in as is up to
    /// the URL it is given; skill code gets the shared writer login.
    pub postgres: bool,
    /// More systemd properties, such as `EnvironmentFile=` or
    /// `LoadCredential=`. Seatbelt has no equivalent and ignores them.
    pub extra: Vec<String>,
    /// The unit's name, for a service the server stops by name. A run leaves
    /// it to systemd.
    pub name: Option<&'static str>,
    /// Reach the internet directly, and nothing on loopback. The door homes
    /// on the relay this way. Without it a run has no network of its own.
    pub internet: bool,
    /// `CPUQuota`, in percent of one CPU.
    pub cpu_percent: u32,
}

impl Default for Unit {
    fn default() -> Self {
        Self {
            timeout_secs: 60,
            memory_max: "1G",
            working_directory: "/tmp",
            binds: Vec::new(),
            egress: None,
            postgres: false,
            extra: Vec::new(),
            name: None,
            internet: false,
            cpu_percent: 200,
        }
    }
}

/// Which backend runs a [`Unit`] on this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// `sudo -n systemd-run`, as the box user, into a throwaway uid.
    Systemd,
    /// `sandbox-exec` with a generated profile, as the service user.
    Seatbelt,
}

impl Backend {
    /// The install manifest's platform decides. A dev checkout has no
    /// manifest and reads as Linux, so a Mac checkout finds no systemd-run
    /// and its debug build runs code directly, as it always has.
    pub fn for_this_server() -> Self {
        match crate::install_manifest::platform() {
            Platform::Linux => Backend::Systemd,
            Platform::Macos => Backend::Seatbelt,
        }
    }

    /// The program this backend needs, for a refusal that names it.
    pub fn program(self) -> &'static str {
        match self {
            Backend::Systemd => "systemd-run",
            Backend::Seatbelt => "sandbox-exec",
        }
    }
}

impl Unit {
    /// The unit's properties. A function of its own so the test can hold the
    /// boundary in place: dropping `DynamicUser` here would run the code as
    /// root.
    pub fn properties(&self) -> Vec<String> {
        let families = if self.internet {
            // Netlink lets iroh see interface changes.
            "RestrictAddressFamilies=AF_INET AF_INET6 AF_NETLINK AF_UNIX"
        } else if self.egress.is_some() {
            "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6"
        } else {
            "RestrictAddressFamilies=AF_UNIX"
        };
        let mut props = Vec::new();
        if self.internet {
            // Nothing on loopback: not the core's API, not Postgres over TCP.
            props.push("IPAddressDeny=localhost".to_string());
        } else {
            props.push("PrivateNetwork=yes".to_string());
        }
        props.extend([
            families.to_string(),
            format!("MemoryMax={}", self.memory_max),
            "MemorySwapMax=0".to_string(),
            "TasksMax=64".to_string(),
            format!("CPUQuota={}%", self.cpu_percent),
            "LimitFSIZE=256M".to_string(),
        ]);
        if self.timeout_secs > 0 {
            props.push(format!("RuntimeMaxSec={}", self.timeout_secs));
        }
        props.extend([
            "DynamicUser=yes".to_string(),
            "ProtectSystem=strict".to_string(),
            "ProtectHome=yes".to_string(),
            "PrivateTmp=yes".to_string(),
            "PrivateDevices=yes".to_string(),
            "ProtectProc=invisible".to_string(),
            "ProcSubset=pid".to_string(),
            "NoNewPrivileges=yes".to_string(),
            "RestrictNamespaces=yes".to_string(),
            "RestrictRealtime=yes".to_string(),
            "LockPersonality=yes".to_string(),
            "SystemCallArchitectures=native".to_string(),
            "SystemCallFilter=@system-service".to_string(),
            "SystemCallErrorNumber=EPERM".to_string(),
            // The throwaway uid changes every run; files it leaves must stay
            // usable by the next one and deletable by the server.
            "UMask=0000".to_string(),
            "CapabilityBoundingSet=".to_string(),
            "RestrictSUIDSGID=yes".to_string(),
            "ProtectKernelTunables=yes".to_string(),
            "ProtectKernelModules=yes".to_string(),
            "ProtectKernelLogs=yes".to_string(),
            "ProtectControlGroups=yes".to_string(),
            "ProtectClock=yes".to_string(),
            "ProtectHostname=yes".to_string(),
            "PrivateIPC=yes".to_string(),
            format!("WorkingDirectory={}", self.working_directory),
        ]);
        if !self.internet {
            // Every host socket lives under /run. A read-only mount does not
            // stop a connect, so the whole tree is replaced and the two the
            // run may use are bound back below.
            props.push("TemporaryFileSystem=/run:ro".to_string());
        }
        // The Postgres socket folder (`database::cluster`): the distro's
        // `/run/postgresql`, bound back into the empty `/run`, or a bundled
        // Postgres's folder outside `/run`, which is hidden unless granted.
        let pg_socket = crate::database::cluster::get().socket_dir;
        if self.postgres {
            props.push(format!("BindReadOnlyPaths=-{}", pg_socket.display()));
        } else if !pg_socket.starts_with("/run") {
            props.push(format!("InaccessiblePaths=-{}", pg_socket.display()));
        }
        // `-` ignores a path that does not exist, so a dev machine or a box laid
        // out differently still starts the unit.
        for path in ["/var/lib/virtues", "/etc/virtues", "/var/lib/postgresql"] {
            props.push(format!("InaccessiblePaths=-{path}"));
        }
        if self.internet {
            // `/run` stays, because the resolver's configuration is there;
            // the sockets in it that lead somewhere on the box do not.
            for path in ["/run/postgresql", "/run/dbus", "/run/user"] {
                props.push(format!("InaccessiblePaths=-{path}"));
            }
        }
        // Wherever this box keeps them, which the fixed list may not name.
        for path in [
            crate::skill_templates::state_root(),
            crate::storage::lake::lake_root(),
            crate::api::code_env::code_root(),
            crate::paths::data_dir(),
        ] {
            props.push(format!("InaccessiblePaths=-{}", path.display()));
        }
        for b in &self.binds {
            let kind = if b.writable { "BindPaths" } else { "BindReadOnlyPaths" };
            props.push(format!("{kind}={}:{}", b.host.display(), b.inside));
        }
        if let Some(socket) = &self.egress {
            props.push(format!("BindPaths={}:{EGRESS_SOCKET}", socket.display()));
        }
        props.extend(self.extra.iter().cloned());
        props
    }

    /// The sandbox for this unit on this server, or `None` when its backend's
    /// program is missing (or Seatbelt is asked for a way out it does not
    /// have yet). Under Seatbelt this makes the run's private scratch folder,
    /// which goes when the [`Running`] it spawns is dropped.
    pub fn sandbox(&self) -> Option<Sandbox> {
        match Backend::for_this_server() {
            Backend::Systemd => {
                crate::skill_runner::which_systemd_run()?;
                Some(Sandbox { unit: self.clone(), backend: Backend::Systemd, scratch: None })
            }
            Backend::Seatbelt => {
                if !Path::new(seatbelt::SANDBOX_EXEC).is_file() {
                    return None;
                }
                if self.egress.is_some() {
                    // The bridge listens on a fixed loopback port inside a
                    // unit's own network; a Mac has one loopback for every
                    // run. Until it takes a port per run, refuse.
                    tracing::warn!("sandbox: an egress socket is not supported under Seatbelt yet");
                    return None;
                }
                let scratch = match seatbelt::make_scratch(&seatbelt::scratch_root()) {
                    Ok(dir) => dir,
                    Err(e) => {
                        tracing::error!(error = %e, "sandbox: could not make the run's scratch folder");
                        return None;
                    }
                };
                Some(Sandbox { unit: self.clone(), backend: Backend::Seatbelt, scratch: Some(scratch) })
            }
        }
    }

    /// `sudo -n systemd-run …` running `argv` in the unit, or `None` when
    /// systemd-run is not installed. `env` is set inside the unit; it is on
    /// the command line, so nothing secret goes in it.
    ///
    /// systemd-run resolves `argv[0]` on the host, before the unit's mounts
    /// exist, so a program inside a bind mount is reached through
    /// `/usr/bin/env`.
    ///
    /// TODO(2026-11-23): migrate `skill_runner::sandboxed` onto
    /// [`Unit::sandbox`], so imported skill code runs under Seatbelt on a
    /// Mac too. It still refuses there, and is the last caller of this.
    pub fn command(&self, argv: &[String], env: &[(&str, &str)]) -> Option<Command> {
        // Behind sudo, systemd-run's absence is a plain non-zero exit, so check
        // for it first to keep the release-build refusal meaningful.
        crate::skill_runner::which_systemd_run()?;
        self.systemd_command(argv, env)
    }

    fn systemd_command(&self, argv: &[String], env: &[(&str, &str)]) -> Option<Command> {
        let mut cmd = Command::new("sudo");
        cmd.args(["-n", "systemd-run"]);
        if let Some(name) = self.name {
            cmd.args(["--unit", name]);
        }
        cmd.args([
            "--pipe",    // wire the unit's stdio to ours
            "--wait",    // block and propagate the exit status
            "--collect", // garbage-collect the transient unit when done
            "--quiet",   // keep systemd-run's own chatter off our stderr
        ]);
        for p in self.properties() {
            cmd.args(["-p", &p]);
        }
        for (k, v) in env {
            cmd.args(["-E", &format!("{k}={v}")]);
        }
        if self.egress.is_some() {
            let proxy = format!("http://127.0.0.1:{BRIDGE_PORT}");
            for k in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
                cmd.args(["-E", &format!("{k}={proxy}")]);
            }
        }
        cmd.arg("--");
        if self.egress.is_some() {
            let exe = std::env::current_exe().ok()?;
            cmd.arg(exe).args(["sandbox-bridge", "--"]);
        }
        cmd.args(argv);
        Some(cmd)
    }
}

/// A [`Unit`] ready to run on this server's backend.
#[derive(Debug)]
pub struct Sandbox {
    unit: Unit,
    backend: Backend,
    /// Seatbelt's private scratch folder, the run's `/tmp`.
    scratch: Option<tempfile::TempDir>,
}

impl Sandbox {
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Where the code sees `inside`: the path itself under systemd, which
    /// mounts each bind there, and the host path under Seatbelt. `/tmp` is
    /// the private scratch folder. A path under no bind is returned as is.
    pub fn seen(&self, inside: &str) -> String {
        if self.backend == Backend::Systemd {
            return inside.to_string();
        }
        let under = |root: &str| -> Option<String> {
            let rest = inside.strip_prefix(root)?;
            (rest.is_empty() || rest.starts_with('/')).then(|| rest.to_string())
        };
        if let (Some(scratch), Some(rest)) = (&self.scratch, under("/tmp")) {
            return format!("{}{rest}", scratch.path().display());
        }
        for b in &self.unit.binds {
            if let Some(rest) = under(&b.inside) {
                return format!("{}{rest}", b.host.display());
            }
        }
        inside.to_string()
    }

    /// The command that runs `argv` in the sandbox, with `env` and nothing
    /// else of the server's environment. Under systemd `env` is on
    /// systemd-run's command line, so nothing secret goes in it; values are
    /// the paths the code sees ([`Sandbox::seen`]).
    pub fn command(&self, argv: &[String], env: &[(&str, &str)]) -> Option<Command> {
        match self.backend {
            Backend::Systemd => self.unit.systemd_command(argv, env),
            Backend::Seatbelt => {
                let scratch = self.scratch.as_ref()?.path();
                let places = seatbelt::Places::of_this_server(scratch);
                let mut cmd = Command::new(seatbelt::SANDBOX_EXEC);
                // The profile allows exactly the program it starts, so a
                // program outside the system's folders (the door, in
                // /usr/local/libexec/virtues) can run.
                let program = argv.first().map(std::path::Path::new);
                cmd.arg("-p").arg(seatbelt::profile_for(&self.unit, &places, program)).arg("--").args(argv);
                cmd.env_clear().envs(env.iter().copied());
                cmd.current_dir(self.seen(self.unit.working_directory));
                Some(cmd)
            }
        }
    }

    /// Spawn `cmd`, from [`Sandbox::command`]. Under Seatbelt the run gets
    /// its own process group, the rlimits in [`seatbelt::Limits`], and a
    /// watchdog that kills the group at the wall-clock and memory limits.
    pub fn spawn(self, mut cmd: Command) -> std::io::Result<Running> {
        match self.backend {
            Backend::Systemd => Running::direct(cmd),
            Backend::Seatbelt => {
                let limits = seatbelt::Limits::for_unit(&self.unit);
                seatbelt::apply(&mut cmd, &limits);
                let child = cmd.spawn()?;
                let group = child.id().map(|pid| pid as i32);
                let watchdog = group.map(|g| seatbelt::Watchdog::start(g, &limits));
                Ok(Running { child, group, watchdog, _scratch: self.scratch })
            }
        }
    }
}

/// Stop the transient unit `name`, when this is a systemd server and it is
/// running. A unit that will not stop is logged: the next start of the same
/// name fails on it.
pub async fn stop_unit(name: &str) {
    if crate::skill_runner::which_systemd_run().is_none() {
        return;
    }
    let out = tokio::process::Command::new("sudo")
        .args(["-n", "systemctl", "stop", &format!("{name}.service")])
        .output()
        .await;
    match out {
        // Exit 5: no such unit, which is the usual case.
        Ok(o) if o.status.success() || o.status.code() == Some(5) => {}
        Ok(o) => tracing::warn!(unit = name, stderr = %String::from_utf8_lossy(&o.stderr).trim(), "could not stop a sandbox unit"),
        Err(e) => tracing::warn!(unit = name, error = %e, "could not stop a sandbox unit"),
    }
}

/// A spawned run. Dropping it kills the run's process group, when it has one,
/// and removes its scratch folder.
#[derive(Debug)]
pub struct Running {
    pub child: Child,
    /// The run's process group under Seatbelt, whose id is the child's pid.
    group: Option<i32>,
    watchdog: Option<seatbelt::Watchdog>,
    _scratch: Option<tempfile::TempDir>,
}

impl Running {
    /// A child with no sandbox of ours around it: a systemd run, whose unit
    /// holds the limits, or a debug build's direct run.
    pub fn direct(mut cmd: Command) -> std::io::Result<Self> {
        Ok(Self { child: cmd.spawn()?, group: None, watchdog: None, _scratch: None })
    }

    /// Which limit the watchdog stopped the run at, if it did.
    pub fn stopped_at(&self) -> Option<seatbelt::Stop> {
        self.watchdog.as_ref().and_then(seatbelt::Watchdog::stopped_at)
    }

    /// Kill the run, every process in its group included, and reap it.
    pub async fn kill(&mut self) {
        if let Some(group) = self.group {
            seatbelt::kill_group(group);
        }
        let _ = self.child.kill().await;
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(group) = self.group {
            seatbelt::kill_group(group);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(egress: Option<&str>) -> Unit {
        Unit {
            timeout_secs: 30,
            memory_max: "1G",
            working_directory: "/work",
            binds: vec![
                Bind { host: "/ws".into(), inside: "/work".into(), writable: true },
                Bind { host: "/env".into(), inside: "/opt/py".into(), writable: false },
            ],
            egress: egress.map(PathBuf::from),
            ..Unit::default()
        }
    }

    #[test]
    fn properties_pin_the_boundary() {
        let props = unit(None).properties();
        for must in [
            "DynamicUser=yes",
            "PrivateNetwork=yes",
            "RestrictAddressFamilies=AF_UNIX",
            "NoNewPrivileges=yes",
            "ProtectSystem=strict",
            "ProtectProc=invisible",
            "MemoryMax=1G",
            "RuntimeMaxSec=30",
            "InaccessiblePaths=-/var/lib/virtues",
            "TemporaryFileSystem=/run:ro",
            "CapabilityBoundingSet=",
            "UMask=0000",
            "BindPaths=/ws:/work",
            "BindReadOnlyPaths=/env:/opt/py",
        ] {
            assert!(props.iter().any(|p| p == must), "missing {must}");
        }
        assert!(
            !props.iter().any(|p| p.starts_with("User=")),
            "a named user would replace the throwaway uid"
        );
        assert!(!props.iter().any(|p| p.contains(EGRESS_SOCKET)), "no way out unless granted");
        assert!(!props.iter().any(|p| p.contains("/run/postgresql")), "no database socket unless granted");
    }

    /// The path a client in the unit takes: an ordinary HTTP client with a
    /// proxy setting, through the bridge, into the egress proxy, out to a
    /// public host. The proxy's own rules are tested in `egress`.
    #[tokio::test]
    async fn a_client_with_a_proxy_setting_reaches_a_public_host_through_the_bridge() {
        use crate::egress::{Grant, Proxy, Resolver};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let upstream = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_addr = upstream.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut s, _) = upstream.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let _ = s.read(&mut buf).await.unwrap();
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\ntides").await.unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("egress.sock");
        let grant = Grant {
            resolver: Resolver::Fixed([("api.example.com".to_string(), vec![upstream_addr])].into()),
            check_address: Arc::new(|_| Ok(())),
            websites: None,
        };
        let proxy = Proxy::start(&socket, grant).unwrap();

        let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tcp.local_addr().unwrap().port();
        let bridge_socket = socket.clone();
        std::thread::spawn(move || bridge::serve(tcp, &bridge_socket));

        let client = reqwest::Client::builder()
            .proxy(reqwest::Proxy::http(format!("http://127.0.0.1:{port}")).unwrap())
            .build()
            .unwrap();
        let body = client.get("http://api.example.com/today").send().await.unwrap().text().await.unwrap();
        assert_eq!(body, "tides");

        let refused = client.get("http://elsewhere.example.com/").send().await.unwrap();
        assert_eq!(refused.status(), 403);
        drop(client);
        for _ in 0..100 {
            if proxy.requests().len() >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let hosts: Vec<_> = proxy.requests().into_iter().map(|r| (r.host, r.refused.is_some())).collect();
        assert!(hosts.contains(&("api.example.com".to_string(), false)), "{hosts:?}");
        assert!(hosts.contains(&("elsewhere.example.com".to_string(), true)), "{hosts:?}");
    }

    /// Skill code reaches Postgres through its socket, and only through it:
    /// the network stays private.
    #[test]
    fn postgres_leaves_only_the_socket_reachable() {
        let mut u = unit(None);
        u.postgres = true;
        let props = u.properties();
        assert!(!props.iter().any(|p| p == "InaccessiblePaths=-/run/postgresql"));
        assert!(props.iter().any(|p| p == "PrivateNetwork=yes"));
        assert!(props.iter().any(|p| p == "InaccessiblePaths=-/var/lib/postgresql"), "the data directory stays hidden");
    }

    /// An egress socket adds the inet families, which reach only the unit's
    /// own loopback, and mounts the socket. The network stays private.
    #[test]
    fn an_egress_socket_is_the_one_way_out() {
        let props = unit(Some("/run/virtues/egress/run1.sock")).properties();
        assert!(props.iter().any(|p| p == "PrivateNetwork=yes"));
        assert!(props.iter().any(|p| p == "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6"));
        assert!(props.iter().any(|p| p == &format!("BindPaths=/run/virtues/egress/run1.sock:{EGRESS_SOCKET}")));
    }
}
