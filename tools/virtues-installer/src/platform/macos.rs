//! The macOS backend: Apple silicon, launchd, a `_virtues` service account
//! and the Postgres the darwin release bundles, run as its own `_virtuespg`
//! account (`platform::postgres`).
//! `agents/plan/macos-server-plan.md` is the design these follow.
//!
//! The release slots sit where Linux keeps them, in
//! `/usr/local/share/virtues/releases`, so `virtues upgrade` and `rollback`
//! flip the same tree on both. The state root is `/usr/local/var/virtues`:
//! macOS manages `/var` itself, and `/usr/local` is where software that
//! doesn't come with macOS lives, kept across macOS updates.
//!
//! Every command that changes the Mac is built as an argument list by a
//! function the tests check, and run by a thin wrapper (`platform::shell`).
//! Re-running the installer over an existing install upgrades it in place:
//! each step checks what is already there and changes only what differs.
//!
//! What the steps do, in order:
//!
//! - **Packages.** Postgres 18 with pgvector from the release. It comes
//!   first because the cluster needs it, and it resolves the release tag the
//!   server tarball then uses.
//! - **Network.** Nothing to install: the server advertises itself
//!   (`server::presence` in core). The Mac keeps its name.
//! - **Accounts.** `_virtues` and `_virtuespg` with their groups, made with
//!   dscl, the `virtues-console` group with the login that ran the install in
//!   it, the state root and the Postgres root.
//! - **Database.** initdb as `_virtuespg`, `com.virtues.postgres`, and the
//!   roles, database and extension the Linux install makes.
//! - **Release, server, services and checks** as on Linux, with launchd for
//!   systemd. The application firewall is checked once the server binary is
//!   on disk ([`allow_through_firewall`]), and changed only with
//!   `--appliance`. Time Machine leaves out what is downloaded or rebuilt
//!   ([`exclude_from_time_machine`]).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};

use super::launchd::{self, LaunchDaemon};
use super::postgres as pg;
use super::shell::{
    as_user, command, ensure_dir, give_tree, output, owner, run_all, run_quiet, sh_quote, shell_argv,
    strings, succeeds, write_private, ROOT,
};
use super::{Layout, Platform};
use crate::config::InstallConfig;
use crate::install::{self, Services};
use crate::mode::{InferenceMode, ValidationReport};
use crate::steps::run_step;
use crate::{download, preflight, storage, ui};

pub(crate) struct MacOs {
    /// Whether this run unpacked a different Postgres build, so a Postgres
    /// already running must restart onto it.
    postgres_replaced: AtomicBool,
}

/// The oldest macOS the installer accepts: the oldest one the repo builds and
/// tests anything for today, the desktop app's `minimumSystemVersion` in
/// `apps/web/src-tauri/tauri.conf.json`. Lower it when the macOS server
/// release is built and tested for an older one.
const MIN_MACOS: (u32, u32) = (26, 2);

/// The release asset names' architecture and system for this backend.
const ARCH: &str = "aarch64";
const OS: &str = "darwin";

/// The group whose members the console socket treats as the owner. Must
/// match core's `console_socket::CONSOLE_GROUP`.
const CONSOLE_GROUP: &str = "virtues-console";

/// The ids a new account or group may take. Below 500 macOS treats an
/// account as a role account and leaves it out of the login window and
/// System Settings, and Apple's own role accounts sit below 400.
const FREE_IDS: std::ops::Range<u32> = 400..500;

const SOCKETFILTERFW: &str = "/usr/libexec/ApplicationFirewall/socketfilterfw";

/// Where the services that run as `_virtues` write their output. launchd
/// has no journal to send it to, and the service account owns this
/// directory, so it can write its own logs.
pub(crate) fn log_dir(cfg: &InstallConfig) -> PathBuf {
    cfg.data_dir.join("logs")
}

/// Where the server asks the root updater for a release
/// (`launchd::UPDATE_COMMANDS`).
pub(crate) fn update_queue_dir(cfg: &InstallConfig) -> PathBuf {
    cfg.data_dir.join("requests")
}

/// Where the root updater writes each command's result for the server
/// (`launchd::updater_script` gives the format). Root owns it, inside the
/// state root, and outside the queue, which the updater empties.
pub(crate) fn update_results_dir(cfg: &InstallConfig) -> PathBuf {
    cfg.data_dir.join("update-results")
}

/// The console socket's folder. The console group may open it, and so reach
/// `console.sock` (core's `console_socket`), and nothing else.
pub(crate) fn console_dir(cfg: &InstallConfig) -> PathBuf {
    cfg.data_dir.join("run")
}

/// The folders of the state root and their modes. The root itself only lets
/// other accounts pass through to [`console_dir`], so every file directly in
/// it is the service account's alone ([`private_files_argv`]) and every
/// other folder is 0700 or holds nothing private (the public search models,
/// the logs for the service account's group).
fn state_dirs(cfg: &InstallConfig) -> Vec<(PathBuf, u32)> {
    vec![
        (cfg.data_dir.clone(), 0o711),
        (console_dir(cfg), 0o750),
        (cfg.data_dir.join("lake"), 0o700),
        (cfg.models_dir(), 0o755),
        (cfg.skill_state_dir(), 0o700),
        (log_dir(cfg), 0o750),
        (update_queue_dir(cfg), 0o700),
    ]
}

/// The LaunchDaemons for the install manifest: the labels in the order a
/// teardown stops them (the server first, Postgres last), and their plists,
/// which uninstall removes once they are stopped.
fn launchd_services(cfg: &InstallConfig, inference: &InferenceMode) -> Services {
    let daemons = launchd::daemons(cfg, inference);
    let mut units: Vec<String> = daemons.iter().map(|d| d.label.to_string()).filter(|l| l != launchd::POSTGRES).collect();
    units.push(launchd::POSTGRES.to_string());
    Services {
        sidecars: units.iter().filter(|l| *l == launchd::EMBED).cloned().collect(),
        extra_files: daemons.iter().map(|d| d.path().display().to_string()).collect(),
        units,
        postgres: Some(pg::manifest_entry(cfg, launchd::POSTGRES)),
    }
}

impl Platform for MacOs {
    const LAYOUT: Layout = Layout {
        platform: "macos",
        prefix: "/usr/local",
        data_dir: "/usr/local/var/virtues",
        service_user: "_virtues",
        postgres_user: "_virtuespg",
        postgres_root: "/usr/local/var/virtues-postgres",
    };

    fn detect() -> Result<Self> {
        Ok(Self { postgres_replaced: AtomicBool::new(false) })
    }

    fn dry_run_plan(&self, cfg: &InstallConfig) -> Vec<String> {
        let mut lines = vec![
            format!(
                "  • Postgres {} + pgvector from {} → {}",
                pg::MAJOR,
                pg::archive_name(ARCH, OS),
                pg::programs_dir(cfg).display()
            ),
            "  • The server advertises _http._tcp on :8000 under this Mac's own name; the name isn't changed".to_string(),
            format!(
                "  • Accounts '{}' and '{}' (dscl, free ids from {} to {}), state root {}",
                cfg.service_user,
                cfg.postgres_user,
                FREE_IDS.start,
                FREE_IDS.end - 1,
                cfg.data_dir.display()
            ),
            format!("  • Group '{CONSOLE_GROUP}', with the login that ran the install in it"),
            format!(
                "  • Postgres cluster at {} (socket only, in {})",
                pg::cluster_dir(cfg).display(),
                pg::socket_dir(cfg).display()
            ),
            format!("  • Release slots in {}", cfg.share_virtues_dir().join("releases").display()),
            format!("  • Virtues binary → {}", cfg.binary_path().display()),
            format!("  • Env file at {}", cfg.env_file_path().display()),
            if cfg.appliance {
                "  • The application firewall lets the server in, when it is on".to_string()
            } else {
                "  • The application firewall: advice only, without --appliance".to_string()
            },
            "  • Time Machine leaves out the models, logs, run folder and upgrade staging".to_string(),
            "  • These LaunchDaemons (com.virtues.embed only when search runs on this Mac's CPU):".to_string(),
        ];
        for daemon in launchd::daemons(cfg, &InferenceMode::Bundled) {
            lines.push(format!("    {}", daemon.path().display()));
            lines.extend(daemon.plist().lines().map(|l| format!("      {l}")));
        }
        lines
    }

    async fn preflight(&mut self, cfg: &mut InstallConfig) -> Result<()> {
        // Apple silicon. `hw.optional.arm64` reads 1 there, even under
        // Rosetta, and an Intel Mac reads 0 or has no such key.
        if stdout_of("sysctl", &["-n", "hw.optional.arm64"]).await.as_deref().and_then(parse_flag) != Some(true) {
            bail!(
                "Virtues runs on Macs with Apple silicon (M1 or later), and this Mac doesn't have \
                 one. Nothing was changed."
            );
        }

        let version = stdout_of("sw_vers", &["-productVersion"]).await;
        let version = version.as_deref().map(str::trim).unwrap_or_default();
        match parse_macos_version(version) {
            Some(v) if v >= MIN_MACOS => ui::ok(&format!("macOS {version} · Apple silicon")),
            Some(_) => bail!(
                "Virtues needs macOS {}.{} or later, and this Mac runs macOS {version}. Nothing was \
                 changed. Update macOS in System Settings, then run the installer again.",
                MIN_MACOS.0,
                MIN_MACOS.1
            ),
            None => {
                ui::ok("Apple silicon");
                ui::warn("macOS version (couldn't read sw_vers)");
            }
        }

        if let Some(login) = &cfg.app_login {
            check_login(login).await?;
            ui::ok(&format!("Installing for the login '{login}'"));
        }

        let memsize = stdout_of("sysctl", &["-n", "hw.memsize"]).await;
        preflight::report_memory(memsize.as_deref().and_then(parse_memsize), "hw.memsize");
        preflight::report_disk(&storage::nearest_existing_ancestor(&cfg.data_dir));

        // FileVault, read only. Either state is the owner's to choose, and
        // each has a consequence for a Mac that is a server. With it on, a
        // restart after a power cut stops at the unlock screen, and no
        // LaunchDaemon on the data volume starts until someone logs in; a
        // macOS update or `fdesetup authrestart` unlocks once by itself.
        match stdout_of("fdesetup", &["status"]).await.as_deref().and_then(parse_filevault) {
            Some(true) => ui::ok(
                "FileVault is on, so after a power cut Virtues starts only once someone logs in on this Mac.",
            ),
            Some(false) => ui::warn(
                "FileVault is off, so your data on this Mac's disk isn't protected by your \
                 password. You can turn it on in System Settings, Privacy & Security, FileVault.",
            ),
            None => ui::warn("FileVault (couldn't read fdesetup status)"),
        }

        if cfg.artifacts_dir.is_none() {
            preflight::report_reachable(&preflight::http_client(), &["https://github.com"]).await;
        }
        // No 5432: Postgres listens only on its socket.
        preflight::report_ports(&[(8000, "virtues"), (18181, "virtues-embed")]);
        preflight::report_network_note();
        Ok(())
    }

    async fn install_packages(&self, cfg: &mut InstallConfig) -> Result<()> {
        let version = download::resolve_version(cfg, ARCH, OS).await?;
        cfg.pinned_version = Some(version.clone());
        if pg::install_programs(cfg, &version, ARCH, OS).await? {
            self.postgres_replaced.store(true, Ordering::SeqCst);
        }
        Ok(())
    }

    async fn enable_updates(&self, _cfg: &InstallConfig) -> Result<()> {
        ui::skip("Security updates are left to macOS (System Settings, General, Software Update)");
        Ok(())
    }

    /// The server advertises itself once it runs (`server::presence` in
    /// core). The application firewall allows programs, not ports, so it
    /// waits for the server binary ([`allow_through_firewall`], from
    /// `configure_server`).
    async fn configure_network(&self, _cfg: &InstallConfig) -> Result<Vec<String>> {
        ui::ok("Bonjour: the server advertises _http._tcp on port 8000 under this Mac's name");
        ui::skip("This Mac keeps its name");
        Ok(Vec::new())
    }

    async fn create_service_user(&self, cfg: &InstallConfig) -> Result<()> {
        let gid = ensure_group(cfg.service_user, "Virtues", None).await?;
        ensure_user(cfg.service_user, "Virtues", gid, &cfg.data_dir).await?;
        let pg_gid = ensure_group(cfg.postgres_user, "Virtues Postgres", None).await?;
        ensure_user(cfg.postgres_user, "Virtues Postgres", pg_gid, &cfg.postgres_root).await?;

        ensure_group(CONSOLE_GROUP, "Virtues console", None).await?;
        // The app names its login. A Terminal install puts in whoever ran it
        // through sudo, as core's console-socket repair does on Linux.
        let login = cfg.app_login.clone().or_else(|| {
            std::env::var("SUDO_USER").ok().filter(|u| u != "root" && is_login_name(u))
        });
        if let Some(login) = login {
            if read_id(&format!("/Users/{login}"), "UniqueID").await.is_some() {
                ensure_member(CONSOLE_GROUP, &login).await?;
            }
        }

        // The service account owns the state root, so everything in it is
        // handled without following a link it may have put there, and a file
        // with a second name is left alone (`give_tree`).
        if let Some(parent) = cfg.data_dir.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let service = owner(cfg.service_user, cfg.service_user)?;
        ensure_dir(&cfg.data_dir, 0o711, service)?;
        // The whole tree, so a folder added by a later release is the
        // service account's too, except the updater's results, which are
        // root's (`update_results_dir`).
        give_tree(&cfg.data_dir, Some(&update_results_dir(cfg)), service)
            .with_context(|| format!("giving {} to {}", cfg.data_dir.display(), cfg.service_user))?;
        let console = owner(cfg.service_user, CONSOLE_GROUP)?;
        // Before `skills` is made, so a server from before the rename to
        // skills keeps its folder.
        crate::install::move_skill_state(&cfg.data_dir)?;
        for (dir, mode) in state_dirs(cfg) {
            ensure_dir(&dir, mode, if dir == console_dir(cfg) { console } else { service })?;
        }
        let root = cfg.data_dir.display().to_string();
        let private = private_files_argv(cfg);
        let private: Vec<&str> = private.iter().map(String::as_str).collect();
        run_quiet(&private, "Make the files in the state root private").await?;
        ui::ok(&format!("State root ready ({root})"));

        pg::prepare_dirs(cfg).await
    }

    async fn provision_database(&self, cfg: &InstallConfig) -> Result<()> {
        pg::init_cluster(cfg).await?;
        pg::write_access_rules(cfg).await?;
        self.start_postgres(cfg).await?;
        pg::wait_ready(cfg).await?;
        // `provision` ends with a reload, which applies new access rules.
        pg::provision(cfg).await
    }

    async fn install_release(&self, cfg: &mut InstallConfig, inference: &InferenceMode) -> Result<()> {
        download::download_binary(cfg, ARCH, OS).await?;
        match inference {
            InferenceMode::Bundled => {
                if !cfg.llama_binary_path().exists() {
                    bail!(
                        "The release has no llama-server, so search can't run on this Mac's CPU. \
                         Run the installer again with VIRTUES_INFERENCE=manual and VIRTUES_EMBED_URL \
                         set to your own embedding server."
                    );
                }
                download::fetch_model(cfg, &cfg.embed_gguf).await?;
                // The same walk as the state root (`give_tree`), which
                // refuses a link in place of the folder.
                give_tree(&cfg.models_dir(), None, owner(cfg.service_user, cfg.service_user)?)
                    .context("giving the models to the service account")?;
            }
            InferenceMode::Manual { .. } => ui::skip("Manual inference — skipping local sidecar provisioning"),
        }
        if cfg.pdfium_lib_path().exists() {
            ui::ok(&format!("libpdfium → {}", cfg.pdfium_lib_path().display()));
        } else {
            ui::warn(&format!(
                "This release has no {}, so the server can't read the text in PDFs.",
                download::PDFIUM_DYLIB
            ));
        }
        Ok(())
    }

    /// The manifest and env file come first: bringup and `virtues migrate`
    /// read both. bringup runs as the server's account, then `virtues
    /// migrate` runs as root, so core's root repairs (`db-logins` among them)
    /// run on a database bringup has migrated. A re-run takes the same
    /// steps in the same order.
    async fn configure_server(
        &self,
        cfg: &InstallConfig,
        inference: &InferenceMode,
        validation: Option<&ValidationReport>,
        firewall: &[String],
    ) -> Result<()> {
        let mut firewall = firewall.to_vec();
        firewall.extend(allow_through_firewall(cfg).await);
        install::write_install_manifest(cfg, inference, &firewall, &launchd_services(cfg, inference))?;
        install::write_env_file(cfg, inference, validation).await?;

        let script = format!(
            "set -a; . {}; set +a; exec {} bringup",
            sh_quote(&cfg.env_file_path().display().to_string()),
            sh_quote(&cfg.binary_path().display().to_string()),
        );
        run_step("Load env + run virtues bringup", as_service(cfg, &shell_argv(&script))).await?;
        install::run_root_repairs(cfg, &["migrate"], Some(Path::new("/"))).await;
        Ok(())
    }

    async fn register_services(&self, cfg: &InstallConfig, inference: &InferenceMode) -> Result<()> {
        ensure_dir(Path::new(launchd::UPDATER_LOG_DIR), 0o755, ROOT)?;
        exclude_from_time_machine(cfg).await?;

        let wanted = launchd::daemons(cfg, inference);
        for label in launchd::ALL {
            if wanted.iter().any(|d| d.label == label) {
                continue;
            }
            let plist = launchd::plist_path(label);
            if is_loaded(label).await {
                run_step(&format!("Stop {label}"), command(&launchctl_argv("bootout", label))).await?;
            }
            if plist.exists() {
                fs::remove_file(&plist).with_context(|| format!("removing {}", plist.display()))?;
                ui::ok(&format!("Removed {label}, which this install no longer runs"));
            }
        }

        for daemon in &wanted {
            let load = load_daemon(daemon).await?;
            // A job already running keeps the binary it started with. Restart
            // the ones that run a program from the release, so the server
            // serves the schema bringup just migrated to.
            if load == Load::Unchanged && [launchd::SERVER, launchd::EMBED].contains(&daemon.label) {
                run_step(
                    &format!("Restart {} on the new release", daemon.label),
                    command(&launchctl_kickstart_argv(daemon.label)),
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn verify(&self, cfg: &InstallConfig, inference: &InferenceMode) -> Result<u32> {
        let mut issues = 0u32;
        let logs = log_dir(cfg);

        if succeeds(command(&pg::pg_isready_argv(cfg))).await {
            ui::ok(&format!("Postgres answers on its socket in {}", pg::socket_dir(cfg).display()));
        } else {
            ui::warn(&format!(
                "Postgres isn't answering on its socket in {}, so {}.",
                pg::socket_dir(cfg).display(),
                pg::log_hint(cfg)
            ));
            issues += 1;
        }

        if succeeds(as_service(cfg, &pg::server_check_argv(cfg))).await {
            ui::ok("Postgres reachable as 'virtues' (peer auth)");
        } else {
            ui::warn("Postgres connection as 'virtues' failed");
            issues += 1;
        }

        if server_answers().await {
            ui::ok("The server answers on port 8000");
        } else {
            ui::warn(&format!(
                "The server isn't answering on port 8000. Its log is {}.",
                logs.join("server.log").display()
            ));
            issues += 1;
        }

        issues += install::check_sql(as_service(cfg, &shell_argv(&install::query_probe(cfg)))).await?;

        match inference {
            InferenceMode::Bundled => {
                let log = format!("its log is {}", logs.join("embed.log").display());
                issues += install::check_embed(cfg, launchd::EMBED, &log).await?;
            }
            InferenceMode::Manual { .. } => {
                ui::skip("Manual inference — endpoints validated earlier, no local sidecars to probe")
            }
        }

        issues += install::check_binary(cfg).await;
        Ok(issues)
    }

    async fn pair_for_app(&self, cfg: &InstallConfig) -> Result<String> {
        let argv = super::pair_argv(cfg, &["pair", "--no-wait", "--json"]);
        let mut why = String::from("it printed nothing");
        // The server may still be finishing its start when the checks end.
        for attempt in 0..5 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            let out = as_service(cfg, &argv).stdin(std::process::Stdio::null()).output().await?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            if out.status.success() {
                if let Some(json) = pairing_json(&stdout) {
                    return Ok(json);
                }
                why = "it printed no pairing code".to_string();
            } else {
                let stderr = String::from_utf8_lossy(&out.stderr);
                why = stderr
                    .lines()
                    .rev()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .unwrap_or("it exited with an error")
                    .to_string();
            }
        }
        bail!(
            "The server is installed, but `virtues pair --no-wait --json` didn't give a pairing code ({why}). \
             Open the Virtues app and connect to this Mac at http://127.0.0.1:8000, or run \
             `sudo -u _virtues virtues pair` in Terminal for a code."
        )
    }
}

/// Every file directly in the state root (the env file among them, which
/// `write_env_file` already makes 0600) loses its group and other bits. The
/// root is 0711, so another account could open a file there whose name it
/// guessed. `-type f` passes over links, and `chmod -h` changes a link put
/// in a file's place instead of what it points at. `-links 1` passes over a
/// file with a second name: the service account can hard-link a root-owned
/// file on the same volume into the state root, since macOS has no
/// `protected_hardlinks`, and root would then change that file's mode.
fn private_files_argv(cfg: &InstallConfig) -> Vec<String> {
    let root = cfg.data_dir.display().to_string();
    strings(&["find", &root, "-maxdepth", "1", "-type", "f", "-links", "1", "-exec", "chmod", "-h", "go-rwx", "{}", "+"])
}

/// `argv` run as the server's account, from the state root.
fn as_service(cfg: &InstallConfig, argv: &[String]) -> tokio::process::Command {
    as_user(cfg.service_user, &cfg.data_dir, argv)
}

impl MacOs {
    /// Load `com.virtues.postgres`, restarting a running Postgres when its
    /// plist or its build changed. Postgres stops on SIGTERM only once every
    /// session has ended, and the server keeps a pool open, so the server is
    /// stopped first; `register_services` starts it again.
    async fn start_postgres(&self, cfg: &InstallConfig) -> Result<()> {
        let daemon = launchd::postgres(cfg);
        let changed = fs::read_to_string(daemon.path()).ok().as_deref() != Some(daemon.plist().as_str());
        if is_loaded(launchd::POSTGRES).await && (changed || self.postgres_replaced.load(Ordering::SeqCst)) {
            if is_loaded(launchd::SERVER).await {
                run_step("Stop the server while Postgres restarts", command(&launchctl_argv("bootout", launchd::SERVER)))
                    .await?;
            }
            run_step("Stop Postgres to restart it", command(&launchctl_argv("bootout", launchd::POSTGRES))).await?;
        }
        load_daemon(&daemon).await?;
        Ok(())
    }
}

// ────────────────────────────────────────────────────────────────────────
// Accounts and groups
// ────────────────────────────────────────────────────────────────────────

/// A login the installer may put in the console group: a short name macOS
/// accepts, not an option.
fn is_login_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// `--from-app <login>` names a person's login on this Mac: a local account
/// with a uid from 500, the range macOS gives people. Changes nothing.
async fn check_login(login: &str) -> Result<()> {
    if !is_login_name(login) {
        bail!("--from-app needs the short name of a login on this Mac, and '{login}' isn't one. Nothing was changed.");
    }
    match read_id(&format!("/Users/{login}"), "UniqueID").await {
        Some(uid) if uid >= 500 => Ok(()),
        Some(_) => bail!("'{login}' is a system account, not a person's login. Nothing was changed."),
        None => bail!("There is no login named '{login}' on this Mac. Nothing was changed."),
    }
}

fn dscl_read_argv(record: &str, key: &str) -> Vec<String> {
    strings(&["dscl", ".", "-read", record, key])
}

fn dscl_list_argv(dir: &str, key: &str) -> Vec<String> {
    strings(&["dscl", ".", "-list", dir, key])
}

/// The commands that make a group with `gid`.
fn create_group_argvs(name: &str, gid: u32, real_name: &str) -> Vec<Vec<String>> {
    let record = format!("/Groups/{name}");
    let gid = gid.to_string();
    vec![
        strings(&["dscl", ".", "-create", &record]),
        strings(&["dscl", ".", "-create", &record, "PrimaryGroupID", &gid]),
        strings(&["dscl", ".", "-create", &record, "RealName", real_name]),
        strings(&["dscl", ".", "-create", &record, "Password", "*"]),
    ]
}

/// The commands that make a hidden role account: no password, no login
/// shell, its home `home`, its group `gid`.
fn create_account_argvs(name: &str, real_name: &str, uid: u32, gid: u32, home: &Path) -> Vec<Vec<String>> {
    let record = format!("/Users/{name}");
    let home = home.display().to_string();
    let (uid, gid) = (uid.to_string(), gid.to_string());
    let set = |key: &str, value: &str| strings(&["dscl", ".", "-create", &record, key, value]);
    vec![
        strings(&["dscl", ".", "-create", &record]),
        set("UniqueID", &uid),
        set("PrimaryGroupID", &gid),
        set("UserShell", "/usr/bin/false"),
        set("NFSHomeDirectory", &home),
        set("RealName", real_name),
        set("Password", "*"),
        set("IsHidden", "1"),
    ]
}

fn add_member_argv(group: &str, login: &str) -> Vec<String> {
    strings(&["dseditgroup", "-o", "edit", "-a", login, "-t", "user", group])
}

fn is_member_argv(group: &str, login: &str) -> Vec<String> {
    strings(&["dseditgroup", "-o", "checkmember", "-m", login, group])
}

/// One numeric attribute of a directory record, or `None` when the record
/// or the attribute doesn't exist.
async fn read_id(record: &str, key: &str) -> Option<u32> {
    let out = output(&dscl_read_argv(record, key)).await?;
    parse_dscl_value(&out, key)?.parse().ok()
}

/// Every uid and gid in use on this Mac.
async fn used_ids() -> Result<BTreeSet<u32>> {
    let mut used = BTreeSet::new();
    for (dir, key) in [("/Users", "UniqueID"), ("/Groups", "PrimaryGroupID")] {
        let list = output(&dscl_list_argv(dir, key))
            .await
            .ok_or_else(|| anyhow!("Couldn't list the ids in use (`dscl . -list {dir} {key}` failed). Nothing was created. Run the installer again."))?;
        used.extend(parse_id_list(&list));
    }
    Ok(used)
}

/// The group `name`'s gid, making the group first if it doesn't exist.
async fn ensure_group(name: &str, real_name: &str, preferred: Option<u32>) -> Result<u32> {
    if let Some(gid) = read_id(&format!("/Groups/{name}"), "PrimaryGroupID").await {
        ui::skip(&format!("Group '{name}' already exists"));
        return Ok(gid);
    }
    let gid = pick_free_id(&used_ids().await?, preferred).ok_or_else(|| no_free_id("group", name))?;
    run_all(&format!("Create group '{name}' (gid {gid})"), &create_group_argvs(name, gid, real_name)).await?;
    Ok(gid)
}

/// A role account, made with the same id as its group when that id is free
/// as a uid.
async fn ensure_user(name: &str, real_name: &str, gid: u32, home: &Path) -> Result<()> {
    if read_id(&format!("/Users/{name}"), "UniqueID").await.is_some() {
        ui::skip(&format!("Account '{name}' already exists"));
        return Ok(());
    }
    let uid = pick_free_id(&used_ids().await?, Some(gid)).ok_or_else(|| no_free_id("account", name))?;
    let argvs = create_account_argvs(name, real_name, uid, gid, home);
    run_all(&format!("Create account '{name}' (uid {uid})"), &argvs).await?;
    if read_id(&format!("/Users/{name}"), "UniqueID").await != Some(uid) {
        bail!(
            "dscl reported the {name} account made, but macOS doesn't list it. Restart the Mac, \
             then run the installer again."
        );
    }
    Ok(())
}

async fn ensure_member(group: &str, login: &str) -> Result<()> {
    if succeeds(command(&is_member_argv(group, login))).await {
        ui::skip(&format!("'{login}' is already in the {group} group"));
        return Ok(());
    }
    run_step(&format!("Add '{login}' to the {group} group"), command(&add_member_argv(group, login))).await
}

fn no_free_id(kind: &str, name: &str) -> anyhow::Error {
    anyhow!(
        "Every id from {} to {} is taken, so the {kind} {name} can't be made. Nothing was created. \
         Remove an account or group you no longer use in that range, then run the installer again.",
        FREE_IDS.start,
        FREE_IDS.end - 1
    )
}

/// The first id in [`FREE_IDS`] nobody uses, `preferred` when it is free.
fn pick_free_id(used: &BTreeSet<u32>, preferred: Option<u32>) -> Option<u32> {
    if let Some(p) = preferred.filter(|p| FREE_IDS.contains(p) && !used.contains(p)) {
        return Some(p);
    }
    FREE_IDS.clone().find(|id| !used.contains(id))
}

/// `dscl . -read <record> <key>` prints `Key: value`, or `Key:` and the value
/// on the next line when it is long.
fn parse_dscl_value(out: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    let mut lines = out.lines();
    while let Some(line) = lines.next() {
        if let Some(rest) = line.trim().strip_prefix(&prefix) {
            let rest = rest.trim();
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
            return lines.next().map(|l| l.trim().to_string()).filter(|v| !v.is_empty());
        }
    }
    None
}

/// `dscl . -list <dir> <key>` prints `name   value` per line.
fn parse_id_list(out: &str) -> BTreeSet<u32> {
    out.lines().filter_map(|l| l.split_whitespace().nth(1)?.parse().ok()).collect()
}

// ────────────────────────────────────────────────────────────────────────
// launchd
// ────────────────────────────────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
enum Load {
    /// It wasn't loaded, and now is.
    Started,
    /// Its plist changed, so it was unloaded and loaded again.
    Reloaded,
    /// Loaded already, from the same plist.
    Unchanged,
}

fn launchctl_argv(verb: &str, label: &str) -> Vec<String> {
    strings(&["launchctl", verb, &format!("system/{label}")])
}

fn launchctl_bootstrap_argv(plist: &Path) -> Vec<String> {
    strings(&["launchctl", "bootstrap", "system", &plist.display().to_string()])
}

/// Restart a running job (`-k` kills it first).
fn launchctl_kickstart_argv(label: &str) -> Vec<String> {
    strings(&["launchctl", "kickstart", "-k", &format!("system/{label}")])
}

async fn is_loaded(label: &str) -> bool {
    succeeds(command(&launchctl_argv("print", label))).await
}

/// Write the daemon's plist (root:wheel, 0644, which launchd requires of a
/// system daemon) and make launchd run it from that plist.
async fn load_daemon(daemon: &LaunchDaemon) -> Result<Load> {
    let path = daemon.path();
    let changed = write_private(&path, &daemon.plist(), 0o644, Some(ROOT))?;
    // A job turned off with `launchctl disable` stays off across bootstraps.
    // Installing is asking for it to run.
    let _ = command(&launchctl_argv("enable", daemon.label)).output().await;

    let loaded = is_loaded(daemon.label).await;
    if loaded && !changed {
        return Ok(Load::Unchanged);
    }
    if loaded {
        run_step(&format!("Stop {} to load its new plist", daemon.label), command(&launchctl_argv("bootout", daemon.label)))
            .await?;
    }
    // launchd can still be tearing down a job it just booted out, and then
    // refuses the bootstrap for a moment.
    let mut why = String::new();
    for attempt in 0..5 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let out = command(&launchctl_bootstrap_argv(&path)).output().await?;
        if out.status.success() {
            ui::ok(&format!("Load {}", daemon.label));
            return Ok(if loaded { Load::Reloaded } else { Load::Started });
        }
        why = String::from_utf8_lossy(&out.stderr).trim().to_string();
    }
    bail!(
        "launchd wouldn't load {} ({why}). Check the file with `plutil -lint {}`, then run the installer again.",
        daemon.label,
        path.display()
    )
}

// ────────────────────────────────────────────────────────────────────────
// Application firewall
// ────────────────────────────────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
enum Firewall {
    /// The firewall is off.
    Off,
    /// It blocks every incoming connection, whatever is allowed.
    BlocksAll,
    /// It lets downloaded signed software in on its own, which is how a
    /// Mac comes, and the server is signed.
    AllowsSigned,
    /// It is on and asks about each program. A daemon has nobody to answer
    /// that question, so the server has to be allowed by name.
    AllowByName,
    /// `socketfilterfw` couldn't be read.
    Unknown,
}

/// What the application firewall's three answers mean for the server.
fn firewall_state(global: Option<&str>, block_all: Option<&str>, allow_signed: Option<&str>) -> Firewall {
    match global.and_then(parse_on_off) {
        None => Firewall::Unknown,
        Some(false) => Firewall::Off,
        Some(true) if block_all.and_then(parse_on_off) == Some(true) => Firewall::BlocksAll,
        Some(true) => {
            let downloaded = allow_signed.and_then(|s| {
                s.lines().find(|l| l.to_lowercase().contains("downloaded")).and_then(parse_on_off)
            });
            if downloaded == Some(true) {
                Firewall::AllowsSigned
            } else {
                Firewall::AllowByName
            }
        }
    }
}

/// `socketfilterfw` prints a sentence ending in `enabled` or `disabled`, in
/// a mix of cases across macOS versions, or `State = 1` and `State = 0`.
fn parse_on_off(s: &str) -> Option<bool> {
    let s = s.to_lowercase();
    if s.contains("disabled") || s.contains("state = 0") {
        Some(false)
    } else if s.contains("enabled") || s.contains("state = 1") || s.contains("state = 2") {
        Some(true)
    } else {
        None
    }
}

fn socketfilterfw_argv(args: &[&str]) -> Vec<String> {
    let mut argv = vec![SOCKETFILTERFW.to_string()];
    argv.extend(args.iter().map(|a| a.to_string()));
    argv
}

/// Let the server through the application firewall when the firewall would
/// otherwise stop it. The firewall allows programs, so this runs once the
/// server binary is on disk. A Mac allows downloaded signed software by
/// default, and the server is signed, so most Macs need nothing. One where
/// the owner turned that off gets the server's binary allowed by name, and
/// the rule goes into the manifest for uninstall to remove. The binary sits
/// in a release slot, so `virtues upgrade` has to allow the new slot's. A
/// firewall set to block everything is the owner's choice and is left as it
/// is. Never fails the install: devices away from home reach the server
/// through the relay either way.
///
/// The firewall's rules are the Mac's policy, so only `--appliance` adds
/// one. Without it the same case prints the commands instead, and a rule an
/// earlier run added stays, as does its line in the manifest.
async fn allow_through_firewall(cfg: &InstallConfig) -> Vec<String> {
    let global = output(&socketfilterfw_argv(&["--getglobalstate"])).await;
    let block_all = output(&socketfilterfw_argv(&["--getblockall"])).await;
    let allow_signed = output(&socketfilterfw_argv(&["--getallowsigned"])).await;
    match firewall_state(global.as_deref(), block_all.as_deref(), allow_signed.as_deref()) {
        Firewall::Off => ui::skip("The macOS firewall is off, so it has nothing to allow"),
        Firewall::AllowsSigned => ui::ok("The macOS firewall lets the server in, because it is signed software"),
        Firewall::BlocksAll => ui::warn(
            "The macOS firewall blocks all incoming connections, so devices on your network can't reach \
             this server. To change that, turn off \"Block all incoming connections\" in System Settings, \
             Network, Firewall, Options.",
        ),
        Firewall::Unknown => ui::warn(&format!("Couldn't read the macOS firewall's settings ({SOCKETFILTERFW})")),
        Firewall::AllowByName => {
            let Ok(binary) = fs::canonicalize(cfg.binary_path()) else {
                ui::warn("Couldn't find the server binary to allow it through the macOS firewall");
                return Vec::new();
            };
            let binary = binary.display().to_string();
            if !cfg.appliance {
                ui::skip(&format!(
                    "The macOS firewall asks about each program, so devices on your network can't reach this \
                     server yet. To let it in, run sudo {SOCKETFILTERFW} --add {binary} && sudo {SOCKETFILTERFW} \
                     --unblockapp {binary}, or install again with --appliance."
                ));
                return Vec::new();
            }
            let added = succeeds(command(&socketfilterfw_argv(&["--add", &binary]))).await
                && succeeds(command(&socketfilterfw_argv(&["--unblockapp", &binary]))).await;
            if added {
                ui::ok(&format!("The macOS firewall lets {binary} in"));
                return vec![format!("socketfilterfw:{binary}")];
            }
            ui::warn(&format!(
                "Couldn't allow the server through the macOS firewall. Run: sudo {SOCKETFILTERFW} --add {binary} \
                 && sudo {SOCKETFILTERFW} --unblockapp {binary}"
            ));
        }
    }
    Vec::new()
}

/// The folders Time Machine leaves out: what is downloaded again or rebuilt
/// (the search models, the upgrade staging folder, the logs, and the run
/// folder of sockets). The rest of the state root stays in Time Machine.
/// Time Machine copies from an APFS snapshot, so the Postgres cluster in a
/// backup is a crash-consistent copy, which Postgres recovers from at start
/// as it does after a power cut.
fn time_machine_exclusions(cfg: &InstallConfig) -> Vec<PathBuf> {
    vec![cfg.models_dir(), cfg.share_virtues_dir().join("staging"), log_dir(cfg), console_dir(cfg)]
}

/// `tmutil addexclusion` without `-p` sets a sticky attribute on the folder
/// itself, which stays with it if it moves. It changes no Time Machine
/// setting, and a folder already excluded is left as it is.
fn tmutil_exclude_argv(path: &Path) -> Vec<String> {
    strings(&["tmutil", "addexclusion", &path.display().to_string()])
}

/// Leave the folders in [`time_machine_exclusions`] out of Time Machine.
/// The upgrade staging folder is made first, as `virtues upgrade` makes it
/// (root's, 0700), so the attribute has a folder to sit on. A failure warns:
/// the folders are then backed up too, which wastes space and loses nothing.
async fn exclude_from_time_machine(cfg: &InstallConfig) -> Result<()> {
    ensure_dir(&cfg.share_virtues_dir().join("staging"), 0o700, ROOT)?;
    let mut failed = Vec::new();
    for dir in time_machine_exclusions(cfg) {
        if !succeeds(command(&tmutil_exclude_argv(&dir))).await {
            failed.push(dir.display().to_string());
        }
    }
    if failed.is_empty() {
        ui::ok("Time Machine leaves out the search models, logs, run folder and upgrade staging");
    } else {
        ui::warn(&format!(
            "Couldn't leave {} out of Time Machine, so it backs them up too. To leave them out, run sudo tmutil addexclusion on each.",
            failed.join(", ")
        ));
    }
    Ok(())
}

/// Whether the server's `/health` answers 200, which it does once its
/// database pool connects. It can take a while after a restart.
async fn server_answers() -> bool {
    let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(3)).build() else {
        return false;
    };
    for _ in 0..30 {
        if matches!(client.get("http://127.0.0.1:8000/health").send().await, Ok(r) if r.status().is_success()) {
            return true;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    false
}

/// The pairing object `virtues pair --no-wait --json` printed, on one line.
/// It is the last line that is a JSON object with a `code`, so a line of
/// other output before it is ignored.
fn pairing_json(stdout: &str) -> Option<String> {
    stdout.lines().rev().find_map(|line| {
        let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        value.get("code")?.as_str()?;
        Some(value.to_string())
    })
}

/// A command's standard output when it succeeds. `None` means the value
/// couldn't be read, and each caller says so in what it reports.
async fn stdout_of(program: &str, args: &[&str]) -> Option<String> {
    let mut argv = vec![program.to_string()];
    argv.extend(args.iter().map(|a| a.to_string()));
    output(&argv).await
}

/// A `sysctl -n` boolean: `1` or `0`.
fn parse_flag(s: &str) -> Option<bool> {
    match s.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// `sw_vers -productVersion` (`26.2`, `15.7.1`, `27`) as (major, minor).
fn parse_macos_version(s: &str) -> Option<(u32, u32)> {
    let mut parts = s.trim().split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = match parts.next() {
        Some(m) => m.parse().ok()?,
        None => 0,
    };
    Some((major, minor))
}

/// `sysctl -n hw.memsize` (bytes) in GiB.
fn parse_memsize(s: &str) -> Option<f64> {
    let bytes: u64 = s.trim().parse().ok()?;
    Some(bytes as f64 / 1024.0 / 1024.0 / 1024.0)
}

/// Whether `fdesetup status` says FileVault is on. Its first line is
/// `FileVault is On.` or `FileVault is Off.`, and progress lines can follow
/// while the disk is encrypting or decrypting.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn mac() -> InstallConfig {
        InstallConfig::at(&MacOs::LAYOUT, MacOs::LAYOUT.prefix.into(), MacOs::LAYOUT.data_dir.into())
    }

    #[test]
    fn the_layout_keeps_releases_beside_linux_and_state_in_usr_local_var() {
        let cfg = mac();
        assert_eq!(cfg.share_virtues_dir().join("releases"), Path::new("/usr/local/share/virtues/releases"));
        assert_eq!(cfg.binary_path(), Path::new("/usr/local/bin/virtues"));
        assert_eq!(cfg.data_dir, Path::new("/usr/local/var/virtues"));
        assert_eq!(cfg.env_file_path(), Path::new("/usr/local/var/virtues/virtues.env"));
        assert_eq!(cfg.models_dir(), Path::new("/usr/local/var/virtues/models"));
        assert_eq!(cfg.skill_state_dir(), Path::new("/usr/local/var/virtues/skills"));
        assert_eq!(log_dir(&cfg), Path::new("/usr/local/var/virtues/logs"));
        assert_eq!(update_queue_dir(&cfg), Path::new("/usr/local/var/virtues/requests"));
        assert_eq!(update_results_dir(&cfg), Path::new("/usr/local/var/virtues/update-results"));
        assert_eq!(MacOs::LAYOUT.service_user, "_virtues");
        assert_eq!(MacOs::LAYOUT.postgres_user, "_virtuespg");
        assert_eq!(MacOs::LAYOUT.platform, "macos");
        assert_eq!(pg::cluster_dir(&cfg), Path::new("/usr/local/var/virtues-postgres/data"));
        assert_eq!(cfg.database_url(), "postgres://virtues@%2Fusr%2Flocal%2Fvar%2Fvirtues-postgres%2Frun/virtues");
    }

    /// Other accounts may only pass through the state root to the console
    /// folder, which only the console group may open.
    #[test]
    fn the_state_root_lets_the_console_group_reach_run_only() {
        let cfg = mac();
        let dirs = state_dirs(&cfg);
        let mode = |p: &str| dirs.iter().find(|(d, _)| d == Path::new(p)).map(|(_, m)| *m);
        assert_eq!(mode("/usr/local/var/virtues"), Some(0o711));
        assert_eq!(mode("/usr/local/var/virtues/run"), Some(0o750));
        assert_eq!(console_dir(&cfg), Path::new("/usr/local/var/virtues/run"));
        assert!(
            dirs.iter().filter(|(d, _)| d != &cfg.data_dir).all(|(_, m)| m & 0o007 == 0 || *m == 0o755),
            "only the public models folder is open to others"
        );
        assert_eq!(mode("/usr/local/var/virtues/models"), Some(0o755));
        assert_eq!(
            private_files_argv(&cfg),
            [
                "find",
                "/usr/local/var/virtues",
                "-maxdepth",
                "1",
                "-type",
                "f",
                "-links",
                "1",
                "-exec",
                "chmod",
                "-h",
                "go-rwx",
                "{}",
                "+"
            ]
        );
        assert_eq!(mode("/usr/local/var/virtues/lake"), Some(0o700));
        assert_eq!(mode("/usr/local/var/virtues/skills"), Some(0o700));
        assert_eq!(mode("/usr/local/var/virtues/requests"), Some(0o700));
        assert!(dirs.iter().all(|(_, m)| m & 0o002 == 0), "nothing is world-writable");
    }

    #[test]
    fn the_manifest_lists_the_daemons_in_stop_order() {
        let services = launchd_services(&mac(), &InferenceMode::Bundled);
        assert_eq!(
            services.units,
            ["com.virtues.server", "com.virtues.embed", "com.virtues.updater", "com.virtues.postgres"]
        );
        assert_eq!(services.sidecars, ["com.virtues.embed"]);
        assert!(services.extra_files.contains(&"/Library/LaunchDaemons/com.virtues.server.plist".to_string()));

        let manual = InferenceMode::Manual { embed_url: "http://127.0.0.1:11434".into(), embed_model: "m".into() };
        let services = launchd_services(&mac(), &manual);
        assert!(services.sidecars.is_empty());
        assert!(!services.units.contains(&"com.virtues.embed".to_string()));
    }

    #[test]
    fn the_mac_manifest_records_the_bundled_postgres() {
        let cfg = mac();
        let mut manifest = install::manifest_json(&cfg, "bundled", &[], &launchd_services(&cfg, &InferenceMode::Bundled));
        manifest["written_by"] = "x".into();
        assert_eq!(
            manifest,
            serde_json::json!({
                "profile": "bundled",
                "sidecars": ["com.virtues.embed"],
                "units": ["com.virtues.server", "com.virtues.embed", "com.virtues.updater", "com.virtues.postgres"],
                "firewall": [],
                "data_dir": "/usr/local/var/virtues",
                "models_dir": "/usr/local/var/virtues/models",
                "platform": "macos",
                "service_user": "_virtues",
                "written_by": "x",
                "extra_files": [
                    "/Library/LaunchDaemons/com.virtues.postgres.plist",
                    "/Library/LaunchDaemons/com.virtues.server.plist",
                    "/Library/LaunchDaemons/com.virtues.embed.plist",
                    "/Library/LaunchDaemons/com.virtues.updater.plist",
                ],
                "postgres": {
                    "bundled": true,
                    "bin_dir": "/usr/local/share/virtues/postgres/18/bin",
                    "data_dir": "/usr/local/var/virtues-postgres/data",
                    "socket_dir": "/usr/local/var/virtues-postgres/run",
                    "os_user": "_virtuespg",
                    "root": "/usr/local/var/virtues-postgres",
                    "unit": "com.virtues.postgres",
                },
            })
        );
    }

    #[test]
    fn the_service_account_is_hidden_and_cannot_log_in() {
        let argvs = create_account_argvs("_virtues", "Virtues", 401, 400, Path::new("/usr/local/var/virtues"));
        let joined: Vec<String> = argvs.iter().map(|a| a.join(" ")).collect();
        assert_eq!(
            joined,
            [
                "dscl . -create /Users/_virtues",
                "dscl . -create /Users/_virtues UniqueID 401",
                "dscl . -create /Users/_virtues PrimaryGroupID 400",
                "dscl . -create /Users/_virtues UserShell /usr/bin/false",
                "dscl . -create /Users/_virtues NFSHomeDirectory /usr/local/var/virtues",
                "dscl . -create /Users/_virtues RealName Virtues",
                "dscl . -create /Users/_virtues Password *",
                "dscl . -create /Users/_virtues IsHidden 1",
            ]
        );
        let group: Vec<String> = create_group_argvs("virtues-console", 402, "Virtues console").iter().map(|a| a.join(" ")).collect();
        assert_eq!(group[1], "dscl . -create /Groups/virtues-console PrimaryGroupID 402");
        assert_eq!(group[3], "dscl . -create /Groups/virtues-console Password *");
        assert_eq!(
            add_member_argv("virtues-console", "nick"),
            ["dseditgroup", "-o", "edit", "-a", "nick", "-t", "user", "virtues-console"]
        );
        assert_eq!(dscl_read_argv("/Users/nick", "UniqueID"), ["dscl", ".", "-read", "/Users/nick", "UniqueID"]);
    }

    #[test]
    fn free_ids_skip_what_is_taken() {
        let used: BTreeSet<u32> = [0, 1, 501, 400, 401, 403].into_iter().collect();
        assert_eq!(pick_free_id(&used, None), Some(402));
        assert_eq!(pick_free_id(&used, Some(403)), Some(402), "a taken preference is ignored");
        assert_eq!(pick_free_id(&used, Some(450)), Some(450));
        assert_eq!(pick_free_id(&used, Some(600)), Some(402), "a preference outside the range is ignored");
        let full: BTreeSet<u32> = FREE_IDS.collect();
        assert_eq!(pick_free_id(&full, None), None);
    }

    #[test]
    fn dscl_output_parses() {
        assert_eq!(parse_dscl_value("UniqueID: 501\n", "UniqueID").as_deref(), Some("501"));
        assert_eq!(parse_dscl_value("PrimaryGroupID:\n 20\n", "PrimaryGroupID").as_deref(), Some("20"));
        assert_eq!(parse_dscl_value("No such key: UniqueID\n", "UniqueID"), None);
        let list = "_amavisd                 83\n_virtues                 401\nnick                     501\nbroken\n";
        assert_eq!(parse_id_list(list), [83, 401, 501].into_iter().collect());
    }

    #[test]
    fn only_short_names_are_logins() {
        assert!(is_login_name("nick"));
        assert!(is_login_name("david.okafor"));
        assert!(!is_login_name(""));
        assert!(!is_login_name("-o"));
        assert!(!is_login_name("nick; rm -rf /"));
        assert!(!is_login_name("../Groups/admin"));
    }

    #[test]
    fn launchctl_commands_name_the_system_domain() {
        assert_eq!(launchctl_argv("print", "com.virtues.server"), ["launchctl", "print", "system/com.virtues.server"]);
        assert_eq!(launchctl_argv("bootout", "com.virtues.embed"), ["launchctl", "bootout", "system/com.virtues.embed"]);
        assert_eq!(
            launchctl_bootstrap_argv(Path::new("/Library/LaunchDaemons/com.virtues.server.plist")),
            ["launchctl", "bootstrap", "system", "/Library/LaunchDaemons/com.virtues.server.plist"]
        );
        assert_eq!(
            launchctl_kickstart_argv("com.virtues.server"),
            ["launchctl", "kickstart", "-k", "system/com.virtues.server"]
        );
    }

    #[test]
    fn time_machine_leaves_out_only_what_is_rebuilt_or_downloaded() {
        let cfg = mac();
        assert_eq!(
            time_machine_exclusions(&cfg),
            [
                PathBuf::from("/usr/local/var/virtues/models"),
                PathBuf::from("/usr/local/share/virtues/staging"),
                PathBuf::from("/usr/local/var/virtues/logs"),
                PathBuf::from("/usr/local/var/virtues/run"),
            ]
        );
        assert!(!time_machine_exclusions(&cfg).iter().any(|p| p == &cfg.data_dir || p == &pg::cluster_dir(&cfg)));
        assert_eq!(
            tmutil_exclude_argv(Path::new("/usr/local/var/virtues/logs")),
            ["tmutil", "addexclusion", "/usr/local/var/virtues/logs"],
            "no -p, which would change Time Machine's own settings"
        );
    }

    #[test]
    fn the_firewall_is_changed_only_when_it_would_stop_the_server() {
        let on = Some("Firewall is enabled. (State = 1)\n");
        let off = Some("Firewall is disabled. (State = 0)\n");
        let block = Some("Firewall has block all state set to enabled.\n");
        let open = Some("Firewall has block all state set to disabled.\n");
        let signed = Some("Automatically allow built-in signed software ENABLED.\nAutomatically allow downloaded signed software ENABLED.\n");
        let unsigned = Some("Automatically allow built-in signed software ENABLED.\nAutomatically allow downloaded signed software DISABLED.\n");
        assert_eq!(firewall_state(off, open, signed), Firewall::Off);
        assert_eq!(firewall_state(on, block, signed), Firewall::BlocksAll);
        assert_eq!(firewall_state(on, open, signed), Firewall::AllowsSigned);
        assert_eq!(firewall_state(on, open, unsigned), Firewall::AllowByName);
        assert_eq!(firewall_state(on, None, None), Firewall::AllowByName);
        assert_eq!(firewall_state(None, open, signed), Firewall::Unknown);
        assert_eq!(
            socketfilterfw_argv(&["--add", "/usr/local/share/virtues/releases/v1-abc/virtues"]),
            [SOCKETFILTERFW, "--add", "/usr/local/share/virtues/releases/v1-abc/virtues"]
        );
    }

    #[test]
    fn the_pairing_code_is_the_last_json_object_with_a_code() {
        let out = "Starting\n{\"code\":\"ABCD-1234\",\n";
        assert_eq!(pairing_json(out), None, "half an object is not a code");
        let out = "note: the server is starting\n{\"code\": \"ABCD-1234\", \"addresses\": [\"http://127.0.0.1:8000\"], \"expires_at\": \"2026-01-01T00:10:00Z\"}\n";
        let json = pairing_json(out).unwrap();
        assert!(!json.contains('\n'));
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["code"], "ABCD-1234");
        assert_eq!(value["addresses"][0], "http://127.0.0.1:8000");
        assert_eq!(pairing_json("{\"error\":\"no server\"}\n"), None);
    }

    #[test]
    fn macos_versions_parse_and_compare() {
        assert_eq!(parse_macos_version("26.2\n"), Some((26, 2)));
        assert_eq!(parse_macos_version("15.7.1"), Some((15, 7)));
        assert_eq!(parse_macos_version("27"), Some((27, 0)));
        assert_eq!(parse_macos_version(""), None);
        assert_eq!(parse_macos_version("Sequoia"), None);
        assert!((26, 2) >= MIN_MACOS);
        assert!((27, 0) >= MIN_MACOS);
        assert!((26, 1) < MIN_MACOS);
        assert!((15, 7) < MIN_MACOS);
    }

    #[test]
    fn sysctl_values_parse() {
        assert_eq!(parse_flag("1\n"), Some(true));
        assert_eq!(parse_flag("0"), Some(false));
        assert_eq!(parse_flag(""), None);
        assert_eq!(parse_memsize("17179869184\n"), Some(16.0));
        assert_eq!(parse_memsize("8589934592"), Some(8.0));
        assert_eq!(parse_memsize("lots"), None);
    }

    #[test]
    fn filevault_state_parses() {
        assert_eq!(parse_filevault("FileVault is On.\n"), Some(true));
        assert_eq!(parse_filevault("FileVault is Off.\n"), Some(false));
        assert_eq!(
            parse_filevault("FileVault is On.\nEncryption in progress: Percent completed = 41.2\n"),
            Some(true)
        );
        assert_eq!(parse_filevault("fdesetup: command not found\n"), None);
    }
}
