//! The Linux backend's install steps (`platform::linux` runs them in order)
//! — typed ports of bash install.sh's functions.
//!
//! Each function is one logical install operation that the bash version
//! handled inside a `step "Label" cmd` invocation. The cliclack spinner
//! wraps the shell-out; on success we print a `✓ Label`, on failure we
//! surface the last lines of output with full context.
//!
//! Every step is idempotent — running the installer twice on a working
//! box must converge, never regress. Most idempotency comes from the
//! underlying CLIs (apt knows the package is installed; systemctl
//! enable is a no-op on enabled units); a few we guard explicitly
//! (env file: skip if exists, never rotate the encryption key).

use anyhow::{anyhow, bail, Context, Result};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use tokio::process::Command;

use crate::config::{InstallConfig, PostgresSource};
use crate::mode::{InferenceMode, ValidationReport};
use crate::platform::postgres as pg;
use crate::platform::shell::{give_tree, owner, read_private, write_private};
use crate::steps::{run_step, PkgMgr, Target};
use crate::ui;

// ────────────────────────────────────────────────────────────────────────
// System dependencies (apt/dnf): ca-certs, tmux, libgomp, and Postgres on a
// box that keeps the distro's
// ────────────────────────────────────────────────────────────────────────

/// The system packages. `distro_postgres` is a box that keeps the distro's
/// Postgres (`linux::choose_postgres`); every other install runs the bundled
/// one (`platform::postgres`) and takes no Postgres package.
pub async fn install_deps(target: &Target, distro_postgres: bool) -> Result<()> {
    match target.pkg_mgr {
        PkgMgr::Apt => install_deps_apt(target, distro_postgres).await,
        PkgMgr::Dnf => install_deps_dnf(distro_postgres).await,
        PkgMgr::Pacman => install_deps_pacman(distro_postgres).await,
    }
}

async fn install_deps_apt(target: &Target, distro_postgres: bool) -> Result<()> {
    // Pre-flight already refreshed the package lists and decided where
    // Postgres 18 comes from. add_pgdg_repo() is idempotent.
    if distro_postgres {
        add_pgdg_repo(target).await?;
        apt_install("Postgres 18 + pgvector", &["postgresql-18", "postgresql-18-pgvector"]).await?;
    }
    apt_install("ca-certificates + curl", &["ca-certificates", "curl"]).await?;
    // The web terminal runs its shell inside tmux so a closed tab or a dropped
    // connection detaches instead of killing whatever is running. Without tmux
    // it degrades to a bare shell that dies with the websocket.
    apt_install("tmux (terminal sessions)", &["tmux"]).await?;
    // `llama-server` (from our own tarball) links libgomp, and a minimal Ubuntu
    // has no reason to carry it — a cloud image, a container base, a netboot
    // install. Missing, both inference sidecars die at exec with
    //   error while loading shared libraries: libgomp.so.1
    // which systemd reports as status=127 and then buries under its own restart
    // spam. The install itself still reports success: `install_inference` only
    // checks that the binary EXISTS, and the health probe's miss is a warning.
    // Found on a fresh 24.04 arm64 box on 2026-09-03, restart counter at 54.
    apt_install("libgomp (llama-server runtime)", &["libgomp1"]).await?;

    if distro_postgres {
        systemctl(&["enable", "--now", "postgresql"], "Enable postgresql").await?;
    }
    Ok(())
}

/// Automatic OS security patching, with `--appliance`.
///
/// The system layer (kernel, OpenSSL, Postgres, everything from the package
/// manager) is not carried in a Virtues release, so `virtues upgrade` cannot
/// patch it. The distro's own updater closes that: the server pulls security
/// fixes on a timer and applies them itself.
///
/// Security updates only, never feature updates, so an unwatched server never
/// moves a package to a new feature version under itself. No automatic
/// reboot: userspace fixes apply at once, and a kernel fix waits for the next
/// reboot the owner chooses.
///
/// Fedora is skipped with a pointer to `dnf-automatic`: its configuration has
/// not been tested here.
///
/// Without `--appliance` it changes nothing and says how to turn them on.
/// A box an earlier run already set up keeps its updates either way.
pub async fn enable_security_updates(target: &Target, appliance: bool) -> Result<()> {
    if !appliance {
        if target.pkg_mgr == PkgMgr::Apt && Path::new(UNATTENDED_CONF_PATH).exists() {
            ui::skip("Automatic OS security updates are on, from an earlier install");
        } else {
            ui::skip(security_updates_advice(target.pkg_mgr));
        }
        return Ok(());
    }
    match target.pkg_mgr {
        PkgMgr::Apt => enable_unattended_upgrades().await,
        PkgMgr::Dnf => {
            ui::skip("Automatic security updates: turn on dnf-automatic to have Fedora apply them");
            Ok(())
        }
        PkgMgr::Pacman => {
            ui::skip(security_updates_advice(PkgMgr::Pacman));
            Ok(())
        }
    }
}

async fn enable_unattended_upgrades() -> Result<()> {
    apt_install("Automatic security updates", &["unattended-upgrades"]).await?;

    fs::create_dir_all("/etc/apt/apt.conf.d").context("mkdir apt.conf.d")?;
    fs::write(
        "/etc/apt/apt.conf.d/20auto-upgrades",
        "APT::Periodic::Update-Package-Lists \"1\";\n\
         APT::Periodic::Unattended-Upgrade \"1\";\n",
    )
    .context("writing 20auto-upgrades")?;
    fs::write(UNATTENDED_CONF_PATH, UNATTENDED_CONF).context("writing 52virtues-unattended")?;

    // The timers ship disabled on some server images; enable them explicitly.
    for timer in ["apt-daily.timer", "apt-daily-upgrade.timer"] {
        systemctl_try(&["enable", "--now", timer]).await;
    }
    ui::ok("Automatic OS security updates on (security fixes only, no automatic reboot)");
    Ok(())
}

const UNATTENDED_CONF_PATH: &str = "/etc/apt/apt.conf.d/52virtues-unattended";

/// The line an install without `--appliance` prints instead of turning on
/// security updates.
fn security_updates_advice(pkg_mgr: PkgMgr) -> &'static str {
    match pkg_mgr {
        PkgMgr::Apt => {
            "Automatic OS security updates: left as they are. To turn them on, run sudo apt install \
             unattended-upgrades, or install again with --appliance."
        }
        PkgMgr::Dnf => "Automatic OS security updates: left as they are. To turn them on, set up dnf-automatic.",
        // Arch has one rolling set of packages and no security-only updates,
        // so there is nothing an unwatched server could safely apply itself.
        PkgMgr::Pacman => {
            "Automatic OS security updates: Arch has no security-only updates, so they stay yours to run \
             (sudo pacman -Syu)."
        }
    }
}

const UNATTENDED_CONF: &str = r#"// Installed by virtues-installer.
// Security fixes only, never feature updates on an unwatched server.
Unattended-Upgrade::Allowed-Origins {
    "${distro_id}:${distro_codename}-security";
    "${distro_id}ESMApps:${distro_codename}-apps-security";
    "${distro_id}ESM:${distro_codename}-infra-security";
};
// Never reboot the server out from under its owner. Userspace fixes apply
// immediately; a kernel fix waits for the next reboot.
Unattended-Upgrade::Automatic-Reboot "false";
Unattended-Upgrade::Remove-Unused-Kernel-Packages "true";
Unattended-Upgrade::Remove-New-Unused-Dependencies "true";
"#;

async fn install_deps_dnf(distro_postgres: bool) -> Result<()> {
    // UNVERSIONED, unlike the apt path's pinned `postgresql-18`, so a Fedora
    // box gets whatever its release ships — 16 or 17 today. That asymmetry is
    // known and tolerated rather than accidental: Fedora is a DIY-only target,
    // its Postgres is recent enough for everything we use, and there is no PGDG
    // equivalent worth carrying for it.
    //
    // The cost lands in ONE place, so it is worth naming: `pg_dump` output from
    // a newer server cannot be read by an older `pg_restore`. A backup taken on
    // a Debian or Ubuntu box (18) will not restore onto a Fedora box on 16. If that
    // ever needs to work, this is the line to change.
    if distro_postgres {
        dnf_install("Postgres + pgvector", &["postgresql-server", "postgresql-contrib", "pgvector"]).await?;
    }
    dnf_install("ca-certificates + curl", &["ca-certificates", "curl"]).await?;
    // See the apt path: tmux is what makes web-terminal sessions survive a
    // dropped connection.
    dnf_install("tmux (terminal sessions)", &["tmux"]).await?;
    // See the apt path: llama-server links libgomp, and its absence kills both
    // inference sidecars at exec while the install still reports success.
    // Fedora spells the package without the soname suffix.
    dnf_install("libgomp (llama-server runtime)", &["libgomp"]).await?;

    if distro_postgres {
        if !Path::new("/var/lib/pgsql/data/base").exists() {
            let mut cmd = Command::new("postgresql-setup");
            cmd.arg("--initdb");
            run_step("Init Postgres cluster", cmd).await?;
        }
        systemctl(&["enable", "--now", "postgresql"], "Enable postgresql").await?;
    }
    Ok(())
}

async fn install_deps_pacman(distro_postgres: bool) -> Result<()> {
    // A new install always runs the bundled Postgres, and this installer has
    // never set up Arch's own, so there is no such box to keep.
    if distro_postgres {
        bail!("This machine's Virtues database is in Arch's own Postgres, which the installer doesn't manage.");
    }
    // sudo: the installer and the server run commands as the service user
    // with it, and a minimal Arch has none.
    pacman_install("ca-certificates, curl + sudo", &["ca-certificates", "curl", "sudo"]).await?;
    // See the apt path: tmux is what makes web-terminal sessions survive a
    // dropped connection.
    pacman_install("tmux (terminal sessions)", &["tmux"]).await?;
    // See the apt path: llama-server links libgomp. Arch ships it in gcc-libs.
    pacman_install("gcc-libs (llama-server runtime)", &["gcc-libs"]).await
}

async fn add_pgdg_repo(target: &Target) -> Result<()> {
    // Only when the distro's own archive has no Postgres 18 (pre-flight).
    let Some(codename) = target.pgdg.as_deref() else {
        return Ok(());
    };

    apt_install("apt key tooling", &["curl", "ca-certificates", "gnupg"]).await?;

    fs::create_dir_all("/usr/share/postgresql-common/pgdg")
        .context("creating /usr/share/postgresql-common/pgdg")?;

    let mut cmd = Command::new("curl");
    cmd.args([
        "-fsSL",
        "https://www.postgresql.org/media/keys/ACCC4CF8.asc",
        "-o",
        "/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc",
    ]);
    run_step("PGDG signing key", cmd).await?;

    let line = format!(
        "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] \
         https://apt.postgresql.org/pub/repos/apt {codename}-pgdg main\n"
    );
    fs::write("/etc/apt/sources.list.d/pgdg.list", line)
        .context("writing /etc/apt/sources.list.d/pgdg.list")?;

    let mut cmd = apt();
    cmd.args(["update", "-qq"]);
    run_step("Refresh apt index w/ PGDG", cmd).await
}

fn apt() -> Command {
    let mut c = Command::new("apt-get");
    c.env("DEBIAN_FRONTEND", "noninteractive");
    c
}

async fn apt_install(label: &str, pkgs: &[&str]) -> Result<()> {
    let mut cmd = apt();
    cmd.args(["install", "-y", "-qq"]);
    cmd.args(pkgs);
    run_step(label, cmd).await
}

async fn dnf_install(label: &str, pkgs: &[&str]) -> Result<()> {
    let mut cmd = Command::new("dnf");
    cmd.args(["install", "-y", "-q"]);
    cmd.args(pkgs);
    run_step(label, cmd).await
}

/// Install the packages of `pkgs` this machine doesn't have. One it has is
/// left at the version it is, because on Arch upgrading a single package
/// ahead of the rest of the system (a partial upgrade) can leave it built
/// against newer libraries than the machine has. For the same reason the
/// package lists are not refreshed first (`-Sy`): a stale list fails here,
/// and the person upgrades the whole system.
async fn pacman_install(label: &str, pkgs: &[&str]) -> Result<()> {
    let mut missing = Vec::new();
    for pkg in pkgs {
        // `-Q` succeeds for an installed package, or for one that another
        // installed package provides.
        let have = Command::new("pacman").args(["-Qq", pkg]).output().await.is_ok_and(|o| o.status.success());
        if !have {
            missing.push(*pkg);
        }
    }
    if missing.is_empty() {
        ui::skip(&format!("{label}: already installed"));
        return Ok(());
    }
    let mut cmd = Command::new("pacman");
    cmd.args(["-S", "--noconfirm"]);
    cmd.args(&missing);
    run_step(label, cmd).await.context(
        "pacman couldn't install a package Virtues needs. If its package lists are out of date, run \
         sudo pacman -Syu, then run the installer again",
    )
}

pub(crate) async fn systemctl(args: &[&str], label: &str) -> Result<()> {
    let mut cmd = Command::new("systemctl");
    cmd.args(args);
    run_step(label, cmd).await
}

/// Best-effort `systemctl`: output captured and discarded, failure ignored.
async fn systemctl_try(args: &[&str]) {
    let _ = Command::new("systemctl").args(args).output().await;
}

/// `mkdir -p` the parent, then write the file.
fn install_file(path: &str, body: &str) -> Result<()> {
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent).with_context(|| format!("mkdir {}", parent.display()))?;
    }
    fs::write(path, body).with_context(|| format!("writing {path}"))
}

// ────────────────────────────────────────────────────────────────────────
// Inference sidecar — llama-server hosting the embedding GGUF
// ────────────────────────────────────────────────────────────────────────

/// The embedding sidecar (:18181): llama-server serving one model. The binary
/// comes out of the release tarball (download.rs put it at
/// `cfg.llama_binary_path()`); the GGUF comes from the pinned models release,
/// SHA-verified.
///
/// No reranker: search doesn't rerank (see `search::query` in core), and
/// `virtues upgrade` retires the one older installs ran.
pub async fn install_inference(cfg: &InstallConfig) -> Result<()> {
    let bin = cfg.llama_binary_path();
    if !bin.exists() {
        return Err(anyhow!(
            "llama-server not found at {} — tarball predates the v0.1.1 inference sidecars?",
            bin.display()
        ));
    }

    // Fetch the GGUF (skipped when already on disk — it's SHA-verified at
    // download time and immutable afterwards).
    let models_dir = cfg.models_dir();
    fs::create_dir_all(&models_dir)
        .with_context(|| format!("creating {}", models_dir.display()))?;
    crate::download::fetch_model(cfg, &cfg.embed_gguf).await?;
    // The sidecars run as `virtues` (created earlier in the flow). The GGUFs
    // only need to be readable, so a failure here doesn't stop the install;
    // the ownership is kept uniform when it can be (`give_tree`).
    if let Ok(service) = owner(cfg.service_user, cfg.service_user) {
        let _ = give_tree(&models_dir, None, service);
    }

    // GPU offload depends on the sidecar user being in the host's GPU groups
    // (create_user added `virtues` to them); the hardened unit drops all caps
    // and sets NoNewPrivileges, so the membership only takes effect at runtime
    // if the unit also declares it. Emit a SupplementaryGroups= line for the
    // groups that exist, or nothing on a CPU-only host.
    let supp_groups = match gpu_access_groups().await.as_slice() {
        [] => String::new(),
        groups => format!("SupplementaryGroups={}\n", groups.join(" ")),
    };

    // Write + (re)start the unit. restart rather than just enable --now so an
    // installer re-run picks up unit/binary changes.
    let body = embed_unit(&bin, &models_dir.join(&cfg.embed_gguf), &supp_groups);
    fs::write("/etc/systemd/system/virtues-embed.service", body)
        .context("writing virtues-embed.service")?;
    systemctl(&["daemon-reload"], "Install the inference sidecar unit").await?;
    systemctl(&["enable", "virtues-embed"], "Enable the inference sidecar").await?;
    systemctl(&["restart", "virtues-embed"], "Start the inference sidecar").await
}

/// libpdfium — native PDF text extraction for the `document_extraction`
/// action (agents/record/researcher.md D1). Mode-independent (a CPU parse),
/// SHA-verified from the models bucket like every
/// other model asset, skipped when already present.
pub async fn install_pdfium(cfg: &InstallConfig) -> Result<()> {
    crate::download::fetch_asset(cfg, &cfg.pdfium_asset(), cfg.pdfium_lib_path()).await?;
    // As for the models: readable is enough, so a failure doesn't stop it.
    if let Ok(service) = owner(cfg.service_user, cfg.service_user) {
        let _ = give_tree(&cfg.pdfium_dir(), None, service);
    }
    Ok(())
}

/// The standard Linux groups that gate access to GPU device nodes
/// (`/dev/dri/*` and friends). The llama-server sidecars run unprivileged as
/// `virtues`; without membership in these groups the GPU backend can't open
/// its device nodes and init fails, so llama.cpp silently falls back to CPU.
/// The mechanism is generic (offload via Vulkan/OpenCL). We only wire up groups that actually exist on the
/// host: a CPU-only host has neither and correctly stays on CPU.
async fn gpu_access_groups() -> Vec<&'static str> {
    let mut groups = Vec::new();
    for g in ["video", "render"] {
        let exists = Command::new("getent")
            .args(["group", g])
            .output()
            .await
            .map(|o| o.status.success())
            .unwrap_or(false);
        if exists {
            groups.push(g);
        }
    }
    groups
}

/// The embedding sidecar's unit, for the sidecar at `bin` serving `model`.
/// `supp_groups` is a `SupplementaryGroups=` line or empty.
fn embed_unit(bin: &Path, model: &Path, supp_groups: &str) -> String {
    EMBED_UNIT_TEMPLATE
        .replace("__SUPP_GROUPS__", supp_groups)
        .replace("__BIN__", &bin.display().to_string())
        .replace("__ARGS__", &crate::platform::embed_sidecar_args(model).join(" "))
}

/// Shared shape: loopback-only, runs as `virtues`, read-only filesystem
/// (the GGUF is mmap'd read-only; PrivateTmp covers scratch). The
/// sidecar's flags are `platform::embed_sidecar_args`, which explains each.
///
/// `__SUPP_GROUPS__` is replaced at install time with a `SupplementaryGroups=`
/// line for whatever GPU groups exist (see `gpu_access_groups`), or removed
/// entirely on a CPU-only host — an undefined supplementary group would make
/// systemd fail the unit (216/GROUP), which is worse than CPU fallback.
const EMBED_UNIT_TEMPLATE: &str = r#"[Unit]
Description=Virtues embedding sidecar (llama-server, embeddinggemma-2)
Documentation=https://virtues.com/docs
After=network.target
# Cap the restart loop: Restart=on-failure at RestartSec=5 is 2 starts/10s and
# never trips systemd's default burst of 5, so a permanently-broken sidecar
# loops forever with no `failed` unit to see.
StartLimitIntervalSec=300
StartLimitBurst=5

[Service]
Type=simple
User=virtues
Group=virtues
__SUPP_GROUPS__ExecStart=__BIN__ __ARGS__
Restart=on-failure
RestartSec=5

NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ProtectKernelTunables=true
ProtectControlGroups=true
RestrictSUIDSGID=true
LockPersonality=true
SystemCallArchitectures=native
CapabilityBoundingSet=

[Install]
WantedBy=multi-user.target
"#;

/// Ensure the system locale is UTF-8 (`C.UTF-8` — built into glibc on every
/// target distro; no `locales` package or locale-gen needed).
///
/// This is an install step, not a render-time fallback, on purpose: the
/// brand mark (`∴`) and the box-drawing rules in the setup handoff are
/// multibyte UTF-8, and a `LANG=C` minimal image
/// (or a tmux/screen started under one) renders them as diamonds/mojibake
/// at the worst possible moment — onboarding. Provisioning the locale once
/// keeps every render path single-path. (A terminal that still mangles
/// glyphs after this has a client-side font problem the box can't fix.)
///
/// The system default is OS policy, so it is set only with `--appliance`.
/// Neither Postgres nor the server depends on it: the bundled cluster is made
/// with its own locale (`postgres::initdb_argv`), and a box on the distro's
/// Postgres made its cluster long ago. This run's own children get `C.UTF-8`
/// either way, which glibc always has and which changes nothing on disk.
pub async fn ensure_utf8_locale(persist: bool) -> Result<()> {
    // `locale charmap` reports the charmap of the locale that ACTUALLY
    // resolved — not what the env claims. The distinction matters: ssh
    // forwards the client's LANG (e.g. en_US.UTF-8), but if the box never
    // generated that locale, setlocale silently falls back to C and
    // locale-aware programs (tmux, less) mangle multibyte output while the
    // env still says "UTF-8". Env sniffing is only the fallback for images
    // without the `locale` binary.
    let session_is_utf8 = match tokio::process::Command::new("locale")
        .arg("charmap")
        .output()
        .await
    {
        Ok(out) if out.status.success() => {
            String::from_utf8_lossy(&out.stdout).trim().eq_ignore_ascii_case("utf-8")
        }
        _ => ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .map(|v| v.to_ascii_lowercase().replace('-', "").contains("utf8"))
            .unwrap_or(false),
    };
    if session_is_utf8 {
        ui::skip("Locale already UTF-8");
        return Ok(());
    }
    if !persist {
        ui::skip(
            "System locale: left as it is, and it isn't UTF-8. To set it, run sudo localectl \
             set-locale LANG=C.UTF-8, or install again with --appliance.",
        );
        std::env::set_var("LANG", "C.UTF-8");
        std::env::set_var("LC_ALL", "C.UTF-8");
        return Ok(());
    }

    // Persist the system default. localectl writes /etc/default/locale (or
    // /etc/locale.conf); fall back to writing the file directly on images
    // without it (containers).
    let mut cmd = Command::new("localectl");
    cmd.args(["set-locale", "LANG=C.UTF-8"]);
    if run_step("System locale → C.UTF-8", cmd).await.is_err() {
        fs::write("/etc/default/locale", "LANG=C.UTF-8\n")
            .context("writing /etc/default/locale")?;
        ui::ok("System locale → C.UTF-8 (wrote /etc/default/locale)");
    }

    // Make THIS run consistent too: the vars reach `virtues pair` at the end
    // (sudo's default env_keep preserves LANG/LC_*), so the pairing code and
    // its QR code render under a UTF-8 locale. LC_ALL too: a
    // forwarded-but-ungenerated LC_ALL would otherwise override LANG.
    std::env::set_var("LANG", "C.UTF-8");
    std::env::set_var("LC_ALL", "C.UTF-8");
    Ok(())
}

// ────────────────────────────────────────────────────────────────────────
// Firewall — the ports pairing and the app need
// ────────────────────────────────────────────────────────────────────────

/// The server's iroh UDP port, which the apps use to reach it directly on
/// the same network. Must match `virtues_iroh::DEFAULT_IROH_PORT`, which
/// this crate does not depend on.
const IROH_PORT: u16 = 51820;

/// Open what a device on the same network needs when a firewall is on:
/// TCP 8000 (pairing, the app's address), mDNS on UDP 5353 (the server's own
/// advertisement, `server::presence` in core, answers there) and the iroh UDP
/// port. Fedora Server and RHEL turn firewalld on by default, and with it
/// closed, pairing fails while the install reports success.
///
/// Only firewalld or ufw that is already running is looked at. With `apply`
/// (`--appliance`) it adds what is missing; without it, it changes nothing
/// and prints the command that would. A rule that is already open is left
/// alone and not claimed, so uninstall (which closes exactly the returned
/// rules, through the manifest) never closes something the owner opened, and
/// the manifest keeps the rules an earlier run claimed
/// (`write_install_manifest`). A failure warns and names the command, because
/// the server still runs and a device away from home reaches it through the
/// relay.
///
/// Returns what was added, as `firewalld:port:8000/tcp`,
/// `firewalld:service:mdns` or `ufw:8000/tcp`.
pub async fn open_firewall(apply: bool) -> Result<Vec<String>> {
    let quiet_ok = |prog: &str, args: &[&str]| {
        let mut c = std::process::Command::new(prog);
        c.args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        c.status().is_ok_and(|s| s.success())
    };
    let iroh = format!("{IROH_PORT}/udp");
    let mut added = Vec::new();

    if quiet_ok("firewall-cmd", &["--state"]) {
        let wanted = [("port", "8000/tcp".to_string()), ("service", "mdns".to_string()), ("port", iroh.clone())];
        let missing: Vec<&(&str, String)> = wanted
            .iter()
            .filter(|(kind, what)| !quiet_ok("firewall-cmd", &["--permanent", &format!("--query-{kind}={what}")]))
            .collect();
        let command = format!(
            "sudo firewall-cmd --permanent{} && sudo firewall-cmd --reload",
            missing.iter().map(|(kind, what)| format!(" --add-{kind}={what}")).collect::<String>()
        );
        if missing.is_empty() {
            ui::ok(&format!("Firewall (firewalld): 8000/tcp, mDNS and {iroh} are open"));
        } else if !apply {
            ui::skip_and_keep(&firewall_advice(&command));
        } else {
            let mut ok = true;
            for (kind, what) in missing {
                let add = format!("--add-{kind}={what}");
                let done = quiet_ok("firewall-cmd", &["--permanent", &add]) && quiet_ok("firewall-cmd", &[&add]);
                if done {
                    added.push(format!("firewalld:{kind}:{what}"));
                }
                ok &= done;
            }
            if ok {
                ui::ok(&format!("Firewall (firewalld): 8000/tcp, mDNS and {iroh} are open"));
            } else {
                ui::warn(&format!("Couldn't open the firewall for Virtues. Run: {command}"));
            }
        }
        return Ok(added);
    }

    let status = std::process::Command::new("ufw").arg("status").output().ok();
    let status = status
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .filter(|s| s.contains("Status: active"));
    if let Some(status) = status {
        let open_already = |rule: &str| status.lines().any(|l| l.split_whitespace().next() == Some(rule));
        let missing: Vec<&str> = ["8000/tcp", "5353/udp", iroh.as_str()].into_iter().filter(|r| !open_already(r)).collect();
        let command = missing.iter().map(|r| format!("sudo ufw allow {r}")).collect::<Vec<_>>().join(" && ");
        if missing.is_empty() {
            ui::ok(&format!("Firewall (ufw): 8000/tcp, mDNS (5353/udp) and {iroh} are open"));
        } else if !apply {
            ui::skip_and_keep(&firewall_advice(&command));
        } else {
            let mut ok = true;
            for rule in missing {
                if quiet_ok("ufw", &["allow", rule]) {
                    added.push(format!("ufw:{rule}"));
                } else {
                    ok = false;
                }
            }
            if ok {
                ui::ok(&format!("Firewall (ufw): 8000/tcp, mDNS (5353/udp) and {iroh} are open"));
            } else {
                ui::warn(&format!("Couldn't open the firewall for Virtues. Run: {command}"));
            }
        }
    }
    Ok(added)
}

/// The line an install without `--appliance` prints for a running firewall
/// that keeps devices on the network from the server.
fn firewall_advice(command: &str) -> String {
    format!(
        "Firewall: left as it is, so devices on your network can't find or reach this server yet. \
         To open what they need, run {command}, or install again with --appliance."
    )
}

// ────────────────────────────────────────────────────────────────────────
// Hostname
// ────────────────────────────────────────────────────────────────────────

/// With `apply` (`--appliance`), name the machine `virtues`, so it answers
/// as `virtues.local`. Without it the machine keeps its name, because it
/// may be someone's own computer and not one given over to Virtues. The
/// server advertises itself under whichever name the machine has
/// (`server::presence` in core).
pub async fn configure_hostname(apply: bool) -> Result<()> {
    let current = hostname().await?;
    if current == "virtues" {
        ui::skip("Hostname already 'virtues'");
        return Ok(());
    }
    if !apply {
        ui::skip(&hostname_advice(&current));
        return Ok(());
    }
    if std::env::var("VIRTUES_KEEP_HOSTNAME").as_deref() == Ok("1") {
        ui::warn(&format!(
            "Keeping hostname '{current}' (VIRTUES_KEEP_HOSTNAME=1). \
             Reachable at http://{current}.local:8000, not virtues.local."
        ));
        return Ok(());
    }
    let mut cmd = Command::new("hostnamectl");
    cmd.args(["set-hostname", "virtues"]);
    run_step(&format!("Hostname → virtues (was {current})"), cmd).await
}

/// The line an install without `--appliance` prints for a machine that
/// keeps its name.
fn hostname_advice(current: &str) -> String {
    format!(
        "Hostname: left as '{current}', so this server answers at http://{current}.local:8000. To name \
         this machine virtues, run sudo hostnamectl set-hostname virtues, or install again with --appliance."
    )
}

async fn hostname() -> Result<String> {
    let out = Command::new("hostnamectl").args(["--static"]).output().await?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let h = Command::new("hostname").output().await?;
        Ok(String::from_utf8_lossy(&h.stdout).trim().to_string())
    }
}

// ────────────────────────────────────────────────────────────────────────
// System user + data directory
// ────────────────────────────────────────────────────────────────────────

pub async fn create_user(cfg: &InstallConfig) -> Result<()> {
    let id_out = Command::new("id").arg("-u").arg("virtues").output().await?;
    if id_out.status.success() {
        ui::skip("System user 'virtues' already exists");
    } else {
        let mut cmd = Command::new("useradd");
        cmd.args([
            "--system",
            "--home-dir",
            cfg.data_dir.to_str().unwrap(),
            "--shell",
            "/usr/sbin/nologin",
            "virtues",
        ]);
        run_step("Create system user 'virtues'", cmd).await?;
    }

    // Add `virtues` to the host's GPU-access groups so the inference sidecars
    // can reach the GPU device nodes (else they silently run on CPU — see
    // gpu_access_groups + the sidecar units). Runs on both the fresh and
    // already-exists paths so upgrades of older boxes pick it up; `usermod -aG`
    // is additive and idempotent. No-op on a CPU-only host (no such groups).
    let gpu_groups = gpu_access_groups().await;
    if !gpu_groups.is_empty() {
        let mut cmd = Command::new("usermod");
        cmd.args(["-aG", &gpu_groups.join(","), "virtues"]);
        run_step(
            &format!("Grant 'virtues' GPU access ({})", gpu_groups.join(", ")),
            cmd,
        )
        .await?;
    }

    // `skills` is the writable skills folder. It MUST exist and MUST be owned
    // by the service user before first boot: chat authoring does
    // `create_dir_all` under it as `virtues`, and when nothing created it the
    // failure was a bare `mkdir failed: Permission denied` with no indication
    // of which directory or why. A server from before the rename has it as
    // `applets`, which moves first, so nothing makes an empty `skills` beside it.
    move_skill_state(&cfg.data_dir)?;
    for sub in &["lake", "models", "skills"] {
        fs::create_dir_all(cfg.data_dir.join(sub))
            .with_context(|| format!("creating {}/{sub}", cfg.data_dir.display()))?;
    }
    migrate_skills_out_of_shipped_tree(cfg)?;
    // chown -R virtues:virtues, EXCEPT the Postgres cluster.
    //
    // Appliance boxes from earlier installers keep their cluster at
    // `<data dir>/postgresql`, symlinked from `/var/lib/postgresql`. This
    // installer no longer moves the cluster there, but a reinstall over one of
    // those boxes still finds it, and it belongs to `postgres`. A recursive
    // chown over the whole data dir takes it too, and Postgres then cannot read
    // its own files:
    //
    //     FATAL: could not open file "global/pg_filenode.map": Permission denied
    //
    // The failure surfaces as `createuser` failing, which reads like a Postgres
    // problem and is really an ownership one. On a box without that directory
    // the prune matches nothing.
    //
    // `-prune` rather than a chown of each sibling: subdirectories here are not
    // a fixed list (lake, models, skills, journal, backups, upgrade
    // staging, and whatever comes next), and enumerating them means the next
    // one added is silently left with root ownership.
    //
    // The service account owns this tree, so the walk follows no link it
    // put there and leaves alone a file with a second name, which could be
    // a root-owned file hard-linked in (`give_tree`). Linux turns on
    // `fs.protected_hardlinks` by default, but a host can turn it off. Plain
    // `chown -R` would hand whatever a planted link points at to the
    // service account.
    //
    // The walk also skips what disappears under it. An install over a
    // running server walks a tree the server is writing in, and `find` there
    // failed the install when a temporary file was gone before its `chown`.
    //
    // The state root itself may be a link a person made to another disk, so
    // it is resolved first. The service account has sudo on Linux, and could
    // gain nothing by making that link itself.
    let top = fs::canonicalize(&cfg.data_dir).unwrap_or_else(|_| cfg.data_dir.clone());
    give_tree(&top, Some(&top.join("postgresql")), owner(cfg.service_user, cfg.service_user)?)
        .context("giving the data dir to the service account")?;
    ui::ok("chown data dir (not the Postgres cluster)");

    ui::ok(&format!("Data dir ready ({})", cfg.data_dir.display()));

    // Passwordless sudo, on every install: the server's own updates depend on
    // it (`sudo -n systemd-run … virtues prepare`, core's
    // `service::request_root_verb`), as do the sandbox for model code and the
    // door, so it is part of the server rather than OS policy, and
    // `--appliance` doesn't decide it. It also backs the owner's admin shell.
    // `virtues` is a system account with no password, so interactive sudo has nothing to authenticate
    // against — NOPASSWD is the only thing that works, not just a convenience.
    // Safe here because the only way to reach a `virtues` shell is the web
    // terminal, which takes a paired device with the app's owner proof or
    // the console socket's owner (`console_socket.rs`); there's no local
    // login (shell is /usr/sbin/nologin). Drop-file at 0440, the mode sudo requires.
    let sudoers = "/etc/sudoers.d/virtues";
    fs::write(sudoers, "virtues ALL=(ALL) NOPASSWD: ALL\n")
        .with_context(|| format!("writing {sudoers}"))?;
    fs::set_permissions(sudoers, fs::Permissions::from_mode(0o440))
        .with_context(|| format!("chmod 0440 {sudoers}"))?;
    ui::ok("Granted 'virtues' passwordless sudo (/etc/sudoers.d/virtues)");

    Ok(())
}

// ────────────────────────────────────────────────────────────────────────
// Postgres role + database + pgvector extension
// ────────────────────────────────────────────────────────────────────────

pub async fn provision_db() -> Result<()> {
    if !psql_exists("SELECT 1 FROM pg_roles WHERE rolname='virtues'").await? {
        let mut cmd = Command::new("sudo");
        cmd.args([
            "-u", "postgres",
            "createuser",
            "--no-superuser",
            "--no-createrole",
            "--createdb",
            "virtues",
        ]);
        run_step("Create Postgres role 'virtues'", cmd).await?;
    } else {
        ui::skip("Postgres role 'virtues' already exists");
    }

    provision_separation_roles().await?;

    if !psql_exists("SELECT 1 FROM pg_database WHERE datname='virtues'").await? {
        let mut cmd = Command::new("sudo");
        cmd.args(["-u", "postgres", "createdb", "-O", "virtues", "virtues"]);
        run_step("Create Postgres database 'virtues'", cmd).await?;
    } else {
        ui::skip("Postgres database 'virtues' already exists");
    }

    // pgvector's CREATE EXTENSION requires superuser. Run it as postgres
    // so the virtues role doesn't need elevation later.
    let mut cmd = Command::new("sudo");
    cmd.args([
        "-u", "postgres",
        "psql", "-d", "virtues",
        "-c", "CREATE EXTENSION IF NOT EXISTS vector",
    ]);
    run_step("Install pgvector extension", cmd).await?;

    harden_postgres().await
}

/// The NOLOGIN privilege-separation roles the schema depends on — created here
/// as `postgres`, not by the migrations that declare them.
///
/// These are CLUSTER objects, not database objects. Migration 0052
/// (`virtues_face_reader`) and 0054 (`virtues_applet_writer`) each open with a
/// guarded `CREATE ROLE … NOLOGIN`, and migrations run at pool connect as the
/// `virtues` LOGIN role — which `provision_db` above deliberately creates with
/// `--no-createrole`. So the installer handed the server a role and then the
/// server's own schema demanded a privilege that same installer had just
/// withheld: migration 52 aborts, the server exits, the box never comes up.
/// Every box past 0052 hits it. Neither environment that could have caught it
/// does, and for different reasons — dev makes `virtues` a SUPERUSER
/// (`Makefile`), and CI pre-creates both roles as the superuser in its own
/// setup step, added after this same failure surfaced there first.
///
/// Pre-creating as `postgres` keeps `--no-createrole` intact — the login role
/// still cannot mint roles of its own — and turns each migration's guarded
/// CREATE into the no-op it was written to be.
///
/// NOLOGIN here because their passwords derive from the encryption key, which
/// does not exist yet. `set_db_logins` gives them their logins once it does.
///
/// `WITH ADMIN OPTION` is load-bearing, not belt-and-braces. Each migration
/// follows its CREATE with `GRANT <role> TO current_user` so the pool can
/// `SET ROLE` into it, and since PG16 a GRANT on a role requires ADMIN OPTION
/// on that role. Without it the roles exist, the CREATE is skipped, and the
/// migration fails one line later on the GRANT — the same outage wearing a
/// more confusing error.
async fn provision_separation_roles() -> Result<()> {
    for role in SEPARATION_ROLES {
        if !psql_exists(&format!("SELECT 1 FROM pg_roles WHERE rolname='{role}'")).await? {
            let mut cmd = Command::new("sudo");
            cmd.args(["-u", "postgres", "psql", "-v", "ON_ERROR_STOP=1", "-c"]);
            cmd.arg(format!("CREATE ROLE {role} NOLOGIN"));
            run_step(&format!("Create Postgres role '{role}'"), cmd).await?;
        } else {
            ui::skip(&format!("Postgres role '{role}' already exists"));
        }

        // Unconditional rather than paired with the create above: a cluster
        // that already carries the role may not carry the grant (a box someone
        // unblocked by hand with `ALTER ROLE virtues CREATEROLE`, or a restore
        // from a dump). Re-granting is idempotent.
        let mut cmd = Command::new("sudo");
        cmd.args(["-u", "postgres", "psql", "-v", "ON_ERROR_STOP=1", "-c"]);
        cmd.arg(format!("GRANT {role} TO virtues WITH ADMIN OPTION"));
        run_step(&format!("Grant '{role}' to 'virtues'"), cmd).await?;
    }
    Ok(())
}

/// The NOLOGIN roles [`provision_separation_roles`] creates, on every
/// platform. Must agree with virtues-core/migrations: 0052 (face reader),
/// 0054 (applet writer). A role declared there without a line here
/// reintroduces exactly the failure that function exists to prevent.
pub(crate) const SEPARATION_ROLES: [&str; 2] = ["virtues_face_reader", "virtues_applet_writer"];

/// The WAL and checkpoint settings [`harden_postgres`] explains, set with
/// `ALTER SYSTEM` on every platform. All of them apply on a reload.
pub(crate) const DURABILITY_SETTINGS: [(&str, &str); 5] = [
    ("wal_compression", "lz4"),
    ("checkpoint_timeout", "15min"),
    ("checkpoint_completion_target", "0.9"),
    ("max_wal_size", "4GB"),
    ("min_wal_size", "1GB"),
];

/// Durability tuning for the Postgres cluster.
///
/// Two problems this fixes, both invisible until the day power is yanked from
/// a box in someone's home:
///
///  1. **systemd kills recovery.** The default unit gives Postgres 90s to
///     become ready; after an unclean shutdown WAL replay can take minutes on
///     a large index, so systemd SIGKILLs the server mid-recovery — the exact
///     path to "PANIC: could not locate a valid checkpoint record" that fills
///     the Immich/Home-Assistant forums. A drop-in with `TimeoutStartSec=
///     infinity` lets recovery finish. (The PGDG unit is already `Type=notify`,
///     so it reports ready the instant recovery completes — no fixed guess.)
///
///  2. **Flash wear + WAL volume.** `wal_compression=lz4` shrinks the
///     full-page images that dominate WAL on a write-heavy embedding backfill;
///     stretched checkpoints cut the FPI rate further. Cheap CPU, real flash
///     savings on eMMC/SD/consumer-NVMe without power-loss protection.
///
/// Data checksums (the cheap corruption detector for a hard-unplugged box) can
/// only be set at initdb time, so they're not touched here — that belongs in
/// the cluster-creation path (PG18 defaults them on; a note for the golden
/// image). Idempotent: the drop-in is overwritten, the ALTER SYSTEM settings
/// are last-writer-wins, and a reload (not restart) applies them without
/// disturbing a running box.
async fn harden_postgres() -> Result<()> {
    // Resolve the running PG unit name (PGDG ships `postgresql@NN-main`; the
    // distro meta-unit `postgresql.service` pulls it in). The drop-in has to
    // land on the unit that actually runs the postmaster, so ask systemd which
    // postgresql@* instance is active rather than hardcoding a version.
    let instance = active_pg_instance().await;
    let unit = instance.as_deref().unwrap_or("postgresql");
    let dropin_dir = format!("/etc/systemd/system/{unit}.service.d");
    install_file(
        &format!("{dropin_dir}/virtues-durability.conf"),
        "[Service]\n# Never SIGKILL Postgres mid-WAL-replay after an unclean\n# shutdown — recovery can exceed the 90s default on a large index.\nTimeoutStartSec=infinity\n",
    )?;
    systemctl(&["daemon-reload"], "Postgres: recovery-safe startup timeout").await?;

    // WAL/checkpoint tuning via ALTER SYSTEM (writes postgresql.auto.conf).
    // All reloadable — no restart needed.
    for (k, v) in DURABILITY_SETTINGS {
        let mut cmd = Command::new("sudo");
        cmd.args([
            "-u", "postgres", "psql", "-c",
            &format!("ALTER SYSTEM SET {k} = '{v}'"),
        ]);
        // Best-effort per setting: an older PG without lz4 WAL compression
        // shouldn't abort the whole install — log and continue.
        if run_step(&format!("Postgres: set {k}={v}"), cmd).await.is_err() {
            ui::warn(&format!("Postgres: could not set {k} (older server?) — skipping"));
        }
    }
    let mut cmd = Command::new("sudo");
    cmd.args(["-u", "postgres", "psql", "-c", "SELECT pg_reload_conf()"]);
    run_step("Postgres: reload config", cmd).await
}

/// The active `postgresql@NN-main` instance unit, if the box uses the PGDG
/// multi-version layout. Returns None on distros where `postgresql.service`
/// is itself the running unit (dnf/RHEL), in which case the caller falls back
/// to that name.
async fn active_pg_instance() -> Option<String> {
    let out = Command::new("systemctl")
        .args(["list-units", "--type=service", "--state=active", "--no-legend", "postgresql@*"])
        .output()
        .await
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace()
        .find(|t| t.starts_with("postgresql@") && t.ends_with(".service"))
        .map(|t| t.trim_end_matches(".service").to_string())
}

async fn psql_exists(sql: &str) -> Result<bool> {
    let out = Command::new("sudo")
        .args(["-u", "postgres", "psql", "-tAc", sql])
        .output()
        .await?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(stdout.trim() == "1")
}

// ────────────────────────────────────────────────────────────────────────
// Env file — DATABASE_URL, encryption key, prod URLs
// ────────────────────────────────────────────────────────────────────────

/// EmbeddingGemma's official asymmetric prompt formats (unchanged in
/// EmbeddingGemma 2). Facts about a MODEL, so they live where models are
/// configured — not inside the box's binary, where they used to be the fallback
/// for *every* endpoint, silently prefixing a foreign model's inputs with
/// Gemma's format.
const GEMMA_QUERY_PROMPT: &str = "task: search result | query: ";
const GEMMA_DOC_PROMPT: &str = "title: none | text: ";

/// The inference-related env keys, per mode. Bundled: the loopback sidecar +
/// Gemma's prompts. Manual: mode
/// marker, the user's endpoint URLs, plus the fingerprint + dims recorded by
/// `mode::validate_manual` — the runtime re-embeds the probe strings at boot
/// and refuses to serve search against a silently-swapped model.
fn inference_env_keys(
    mode: &InferenceMode,
    validation: Option<&ValidationReport>,
) -> Vec<(&'static str, String)> {
    match mode {
        // Bundled: the portable CPU llama-server sidecars on loopback, serving
        // EmbeddingGemma 2.
        //
        // Its settings are written HERE, as configuration, because they are facts
        // about a model — not about Virtues. They used to be constants inside the
        // binary (a stored width of 256, Gemma's prompt formats as the
        // fallback for every endpoint), which meant the box could only ever run
        // the one model those constants described, and any other model silently
        // got Gemma's prompt glued onto its inputs.
        //
        //   DIMS          not written: stored at the native 768. EmbeddingGemma is
        //                 Matryoshka-trained, so VIRTUES_EMBED_DIMS=256 would
        //                 work, but on the personal-data eval it gave up half the
        //                 recall gain over gte-small for a 3× lighter index.
        //   PROMPTS       Gemma is asymmetric; queries and documents take
        //                 different prefixes. The right prefix is a property of
        //                 the model, so it is named alongside the model.
        InferenceMode::Bundled => {
            let mut keys = vec![
                ("VIRTUES_INFERENCE", "bundled".to_string()),
                ("VIRTUES_EMBED_URL", "http://127.0.0.1:18181".to_string()),
                ("VIRTUES_EMBED_QUERY_PROMPT", quote_env_value(GEMMA_QUERY_PROMPT)),
                ("VIRTUES_EMBED_DOC_PROMPT", quote_env_value(GEMMA_DOC_PROMPT)),
            ];
            // An accelerator search isn't using yet: Settings → Search keeps
            // pointing at its guide after install (api::search_status).
            if let Some(a) = crate::accel::detect().first() {
                keys.push(("VIRTUES_ACCELERATOR", quote_env_value(&a.label)));
                keys.push(("VIRTUES_ACCELERATOR_GUIDE", a.kind.guide_url().to_string()));
            }
            keys
        }
        InferenceMode::Manual { embed_url, embed_model } => {
            let mut keys = vec![
                ("VIRTUES_INFERENCE", "manual".to_string()),
                ("VIRTUES_EMBED_URL", embed_url.clone()),
                ("VIRTUES_EMBED_MODEL", embed_model.clone()),
            ];
            if let Some(v) = validation {
                keys.push(("VIRTUES_EMBED_FINGERPRINT", v.fingerprint.clone()));
                keys.push(("VIRTUES_EMBED_DIMS", v.dims.to_string()));
                // Only pin non-empty prompts; an empty prefix is the runtime
                // embedder's default for a manual endpoint, so writing it adds
                // noise. A wrong/absent prefix never corrupts the index (it's
                // not part of the fingerprint), only recall quality.
                // Quote prompt values: they carry significant trailing spaces
                // (e.g. "query: ") that both systemd EnvironmentFile and dotenv
                // strip from unquoted values. Quoting preserves them verbatim.
                if !v.query_prompt.is_empty() {
                    keys.push(("VIRTUES_EMBED_QUERY_PROMPT", quote_env_value(&v.query_prompt)));
                }
                if !v.doc_prompt.is_empty() {
                    keys.push(("VIRTUES_EMBED_DOC_PROMPT", quote_env_value(&v.doc_prompt)));
                }
            }
            keys
        }
    }
}

/// Wrap a value in double quotes so systemd's EnvironmentFile and dotenv both
/// preserve significant leading/trailing whitespace (which they strip from
/// unquoted values). Both parsers unescape `\\` and `\"` inside double quotes,
/// so escape those two.
fn quote_env_value(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub async fn write_env_file(
    cfg: &InstallConfig,
    mode: &InferenceMode,
    validation: Option<&ValidationReport>,
) -> Result<()> {
    // The service account owns the folder, so the file is read and written
    // without following a link it may have put in its place.
    let path = cfg.env_file_path();
    if let Some(existing) = read_private(&path)? {
        // Existing file — append any missing required keys without touching
        // anything already in there. Critical: never rotate the encryption
        // key (would invalidate every stored credential).
        return merge_env_file(&path, existing, cfg, mode, validation).await;
    }
    let key = openssl_rand_base64_32().await?;
    let now = chrono_utc_iso();
    let mut body = format!(
        "# Generated by virtues-installer on {now}.\n\
         # DATABASE_URL names a Unix socket -> peer auth, no password.\n\
         DATABASE_URL={database_url}\n\
         VIRTUES_ENCRYPTION_KEY={key}\n\
         ENVIRONMENT=production\n\
         STATIC_DIR={static_dir}\n\
         STORAGE_PATH={storage_path}\n\
         VIRTUES_ATLAS_URL={atlas}\n\
         VIRTUES_API_URL={api}\n\
         VIRTUES_MODELS_DIR={models_dir}\n\
         VIRTUES_PDFIUM_PATH={pdfium_path}\n\
         VIRTUES_SKILLS_DIR={skills_dir}\n\
         VIRTUES_SKILL_STATE_DIR={skill_state_dir}\n\
         VIRTUES_SKILLS_BIN_DIR={skills_bin_dir}\n\
         INSTALL_PREFIX={install_prefix}\n",
        install_prefix = cfg.install_prefix.display(),
        database_url = cfg.database_url(),
        static_dir = cfg.web_dir().display(),
        pdfium_path = cfg.pdfium_lib_path().display(),
        storage_path = cfg.data_dir.join("lake").display(),
        atlas = cfg.atlas_url,
        api = cfg.virtues_api_url,
        models_dir = cfg.models_dir().display(),
        skills_dir = cfg.skills_dir().display(),
        skill_state_dir = cfg.skill_state_dir().display(),
        skills_bin_dir = cfg.skills_bin_dir().display(),
    );
    for (k, v) in inference_env_keys(mode, validation) {
        body.push_str(&format!("{k}={v}\n"));
    }
    write_private(&path, &body, 0o600, Some(owner(cfg.service_user, cfg.service_user)?))?;
    ui::ok(&format!("Wrote {}", path.display()));
    Ok(())
}

/// Append any missing required keys to an existing env file.
///
/// Never touches existing values (especially not VIRTUES_ENCRYPTION_KEY).
/// This is how the installer keeps a re-run idempotent without leaving
/// the user stuck on an older env file that's missing new keys we added
/// in a later version. Today the typical case is VIRTUES_ATLAS_URL and
/// VIRTUES_API_URL, added in v0.1.1.
async fn merge_env_file(
    path: &std::path::Path,
    existing: String,
    cfg: &InstallConfig,
    mode: &InferenceMode,
    validation: Option<&ValidationReport>,
) -> Result<()> {

    // Parse keys present (lines like KEY=...). Comment lines + blanks
    // are ignored.
    let values: std::collections::HashMap<String, String> = existing
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                return None;
            }
            l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches('"').to_string()))
        })
        .collect();
    let present: std::collections::HashSet<String> = values.keys().cloned().collect();
    // A key renamed since takes the old key's value where the file has one,
    // so a folder someone chose is kept.
    let old = |k: &str| values.get(k).filter(|v| !v.is_empty()).cloned();
    let skill_state = old("VIRTUES_APPLET_STATE_DIR")
        .map(|v| moved_location(Path::new(&v), "applets", "skills"))
        .unwrap_or_else(|| cfg.skill_state_dir().display().to_string());
    let former_share = cfg.share_virtues_dir().join("applets").display().to_string();
    let skills_dir = old("VIRTUES_APPLETS_DIR")
        .filter(|v| *v != former_share)
        .unwrap_or_else(|| cfg.skills_dir().display().to_string());
    let skills_bin = old("VIRTUES_APPLETS_BIN_DIR").unwrap_or_else(|| cfg.skills_bin_dir().display().to_string());

    // The full list of keys this installer would write on a fresh
    // install. Anything missing gets appended.
    let mut want: Vec<(&str, String)> = vec![
        ("DATABASE_URL", cfg.database_url()),
        ("ENVIRONMENT", "production".to_string()),
        ("STATIC_DIR", cfg.web_dir().display().to_string()),
        ("STORAGE_PATH", cfg.data_dir.join("lake").display().to_string()),
        ("VIRTUES_ATLAS_URL", cfg.atlas_url.clone()),
        ("VIRTUES_API_URL", cfg.virtues_api_url.clone()),
        ("VIRTUES_MODELS_DIR", cfg.models_dir().display().to_string()),
        ("VIRTUES_SKILLS_DIR", skills_dir),
        ("VIRTUES_SKILL_STATE_DIR", skill_state),
        ("VIRTUES_SKILLS_BIN_DIR", skills_bin),
    ];
    want.extend(inference_env_keys(mode, validation));

    let missing: Vec<&(&str, String)> = want.iter().filter(|(k, _)| !present.contains(*k)).collect();
    if missing.is_empty() {
        ui::skip(&format!("Env file at {} already complete", path.display()));
        return Ok(());
    }

    let mut body = existing;
    if !body.ends_with('\n') {
        body.push('\n');
    }
    body.push_str(&format!("\n# Added by virtues-installer on {}.\n", chrono_utc_iso()));
    for (k, v) in &missing {
        body.push_str(&format!("{k}={v}\n"));
    }
    write_private(path, &body, 0o600, Some(owner(cfg.service_user, cfg.service_user)?))?;
    ui::ok(&format!(
        "Added {} missing keys to {}",
        missing.len(),
        path.display()
    ));
    Ok(())
}

async fn openssl_rand_base64_32() -> Result<String> {
    let out = Command::new("openssl")
        .args(["rand", "-base64", "32"])
        .output()
        .await
        .context("openssl rand")?;
    if !out.status.success() {
        return Err(anyhow!("openssl rand failed"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn chrono_utc_iso() -> String {
    // Skipping a chrono dep just for this — gettimeofday + strftime via
    // libc would be more code than this string is worth. Just use SystemTime
    // and print seconds since epoch in ISO-ish format.
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("epoch-{secs}")
}

// ────────────────────────────────────────────────────────────────────────
// `virtues bringup` — migrations + box identity
// ────────────────────────────────────────────────────────────────────────

pub async fn run_bringup(cfg: &InstallConfig) -> Result<()> {
    let bin = cfg.binary_path();
    if !bin.exists() {
        return Err(anyhow!("virtues binary not installed at {}", bin.display()));
    }
    let env_file = cfg.env_file_path();
    let cmd_str = format!(
        "set -a; . '{env_file}'; set +a; '{bin}' bringup",
        env_file = env_file.display(),
        bin = bin.display(),
    );
    let mut cmd = Command::new("sudo");
    cmd.args(["-u", cfg.service_user, "bash", "-c", &cmd_str]);
    run_step("Load env + run virtues bringup", cmd).await?;
    run_root_repairs(cfg, &["migrate", "--check"], None).await;
    Ok(())
}

/// Give the two restricted Postgres roles their logins before the server
/// first starts. SQL that chat or an applet writes logs in as them, and a box
/// refuses to run that SQL without them (core's `database::restricted`).
///
/// This runs core's own `db-logins` system repair, the one every upgrade
/// runs, so the installer holds no second copy of it. `virtues migrate`
/// started as root runs the system repairs before it drops to the service
/// user. Linux passes `--check`, which applies no migration; the Mac runs it
/// whole. It needs the key in the env file, which is why it comes after
/// `write_env_file`, and root, because the server's role has no CREATEROLE.
/// A failure is not fatal, since the box still serves everything else.
/// `health_check` reports it. `cwd` names the folder to run it from, since
/// the CLI reads a `.env` in its working folder; `None` keeps the
/// installer's own.
pub(crate) async fn run_root_repairs(cfg: &InstallConfig, args: &[&str], cwd: Option<&Path>) {
    let bin = cfg.binary_path();
    let mut cmd = Command::new(&bin);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let out = cmd
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .await;
    match out {
        Ok(o) => {
            // The repairs print one line each when they change or fail
            // something, in the same shape as this installer's own lines.
            for line in String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.contains("system repair `")) {
                println!("{line}");
            }
            if !o.status.success() {
                let stderr = String::from_utf8_lossy(&o.stderr);
                ui::warn(&format!(
                    "`virtues {}` failed ({}): {}",
                    args.join(" "),
                    o.status,
                    stderr.lines().last().unwrap_or("").trim()
                ));
            }
        }
        Err(e) => ui::warn(&format!("could not run {} {}: {e}", bin.display(), args.join(" "))),
    }
}

// ────────────────────────────────────────────────────────────────────────
// systemd unit
// ────────────────────────────────────────────────────────────────────────

pub async fn install_systemd_unit(cfg: &InstallConfig) -> Result<()> {
    fs::write("/etc/systemd/system/virtues.service", server_unit(cfg))
        .context("writing /etc/systemd/system/virtues.service")?;
    systemctl(&["daemon-reload"], "Install systemd unit").await
}

/// The server's unit. It waits for whichever Postgres the box runs: the
/// distro's on its default socket, or the bundled one's unit and socket.
fn server_unit(cfg: &InstallConfig) -> String {
    let (pg_unit, pg_ready) = match cfg.postgres {
        PostgresSource::Distro => ("postgresql.service".to_string(), "pg_isready -h /var/run/postgresql".to_string()),
        PostgresSource::Bundled => (
            format!("{BUNDLED_POSTGRES_UNIT}.service"),
            format!(
                "{} -h {}",
                pg::tool(cfg, "pg_isready").display(),
                pg::socket_dir(cfg).display()
            ),
        ),
    };
    SYSTEMD_UNIT_TEMPLATE
        .replace("__BIN__", &cfg.binary_path().display().to_string())
        .replace("__ARGS__", &crate::platform::SERVER_ARGS.join(" "))
        .replace("__DATA_DIR__", &cfg.data_dir.display().to_string())
        .replace("__PG_UNIT__", &pg_unit)
        .replace("__PG_READY__", &pg_ready)
}

/// The bundled Postgres's systemd unit, without `.service`.
pub(crate) const BUNDLED_POSTGRES_UNIT: &str = "virtues-postgres";

/// The bundled Postgres's unit file.
pub(crate) fn postgres_unit_path() -> &'static str {
    "/etc/systemd/system/virtues-postgres.service"
}

/// The bundled Postgres's unit: its own account, its socket only, ordered
/// before the server.
pub(crate) fn postgres_unit(cfg: &InstallConfig) -> String {
    POSTGRES_UNIT_TEMPLATE
        .replace("__USER__", cfg.postgres_user)
        .replace("__ROOT__", &cfg.postgres_root.display().to_string())
        .replace("__EXEC__", &pg::server_argv(cfg).join(" "))
}

const POSTGRES_UNIT_TEMPLATE: &str = r#"[Unit]
Description=Postgres for Virtues
Documentation=https://virtues.com/docs
Before=virtues.service
# As in virtues.service: never start on an empty folder of the boot disk
# when the data disk isn't mounted.
RequiresMountsFor=__ROOT__

[Service]
Type=simple
User=__USER__
Group=__USER__
ExecStart=__EXEC__
ExecReload=/bin/kill -HUP $MAINPID
# SIGINT is Postgres's fast shutdown, which ends sessions instead of waiting
# for the server to close them. KillMode=mixed sends it to the postmaster
# alone, which then stops its own processes.
KillMode=mixed
KillSignal=SIGINT
# WAL replay after an unclean shutdown can take minutes on a large index, so
# a start is never cut short.
TimeoutStartSec=infinity
TimeoutStopSec=120
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
"#;

const SYSTEMD_UNIT_TEMPLATE: &str = r#"[Unit]
Description=Virtues — your data, on your hardware
Documentation=https://virtues.com/docs
After=__PG_UNIT__ network-online.target
Wants=__PG_UNIT__ network-online.target
# Cap the restart loop. Without it, a box that cannot serve (a bad build, a
# config it won't accept) burns one 120s TimeoutStartSec cycle after another
# forever, with no `failed` unit to see. 5 in 600s, then park.
StartLimitIntervalSec=600
StartLimitBurst=5

# The data directory may be its own filesystem (a separate data disk, as on
# appliance boxes from earlier installers). The app must not start without it mounted.
# Otherwise Postgres initdb's a fresh empty cluster onto the boot disk and the
# box looks healthy while being empty. When the data directory is a plain
# directory on the root filesystem, this only orders the unit after that mount.
RequiresMountsFor=__DATA_DIR__

[Service]
Type=simple
User=virtues
Group=virtues
WorkingDirectory=__DATA_DIR__
EnvironmentFile=-__DATA_DIR__/virtues.env
ExecStartPre=/bin/sh -c 'until __PG_READY__ -d virtues -U virtues -t 1 >/dev/null 2>&1; do sleep 1; done'
ExecStart=__BIN__ __ARGS__
ExecStopPost=__BIN__ report-crash
TimeoutStartSec=120
Restart=on-failure
RestartSec=5

# Sandbox intentionally OFF on THIS unit only. The web terminal
# (/ws/terminal) spawns the owner's admin shell as a child of this process, so
# the shell inherits whatever sandbox this unit has — and a real admin shell
# must do real sysadmin work: sudo to root, write /etc and /usr, install
# packages, run containers, load modules, edit sysctls. Each flag below blocked
# part of that:
#   NoNewPrivileges/RestrictSUIDSGID — blocked sudo's setuid escalation.
#   CapabilityBoundingSet=            — root regained uid 0 but ZERO caps, so
#                                       mount/modprobe/DAC-override still failed.
#   ProtectSystem/ProtectHome         — /usr,/etc,/home mounted read-only.
#   ProtectKernel*/ControlGroups      — blocked sysctl + cgroup writes.
#   RestrictNamespaces                — blocked containers (podman/unshare).
# The box is a single-tenant, owner-operated server; that shell IS the admin
# surface and its security boundary is the auth in front of /ws/terminal (a
# paired device with the owner proof, or the console socket's owner), not
# this sandbox. TRADE-OFF: the network-facing app on :8000
# runs in this same unit, so an RCE in the app now escalates to root — accepted
# deliberately for an owner-operated box. The inference sidecars keep their full
# sandbox; only this human-facing unit is opened up.
NoNewPrivileges=false
RestrictSUIDSGID=false
SystemCallArchitectures=native

[Install]
WantedBy=multi-user.target
"#;

// ────────────────────────────────────────────────────────────────────────
// Post-install health check
// ────────────────────────────────────────────────────────────────────────

/// The sidecar is probed only in bundled mode: a manual-inference box has no
/// local sidecar unit and no GGUFs on disk, and probing for them would report
/// phantom issues on every healthy install.
pub async fn health_check(cfg: &InstallConfig, mode: &InferenceMode) -> Result<u32> {
    let mut issues = 0u32;

    // Postgres reachable via peer auth (no password prompt, no TCP).
    let pg = Command::new("sudo")
        .args(["-u", cfg.service_user])
        .args(pg::server_check_argv(cfg))
        .stdin(std::process::Stdio::null())
        .output()
        .await?;
    if pg.status.success() {
        ui::ok("Postgres reachable as 'virtues' (peer auth)");
    } else {
        ui::warn("Postgres connection as 'virtues' failed");
        issues += 1;
    }

    let mut probe = Command::new("sudo");
    probe.args(["-u", cfg.service_user, "bash", "-c", &query_probe(cfg)]);
    issues += check_sql(probe).await?;

    if let InferenceMode::Bundled = mode {
        issues += check_embed(cfg, "virtues-embed", "journalctl -u virtues-embed").await?;
    } else {
        ui::skip("Manual inference — endpoints validated earlier, no local sidecars to probe");
    }

    issues += check_binary(cfg).await;
    Ok(issues)
}

/// The shell program for [`check_sql`]: the env file loaded as `run_bringup`
/// loads it, then the installed binary's `query` verb.
pub(crate) fn query_probe(cfg: &InstallConfig) -> String {
    format!(
        "set -a; . '{env_file}'; set +a; exec '{bin}' query 'SELECT 1'",
        env_file = cfg.env_file_path().display(),
        bin = cfg.binary_path().display(),
    )
}

/// Chat and applet SQL, run through the installed binary's own `query` verb
/// as the service account (`probe` runs [`query_probe`]), which takes the
/// path chat's `sql_query` takes. A binary that runs that SQL on the
/// restricted logins refuses without them, and its error names the fix. An
/// older binary needs no login, so this reports a problem only where the
/// installed version has one. Returns the number of issues found.
pub(crate) async fn check_sql(mut probe: Command) -> Result<u32> {
    let sql = probe.stdin(std::process::Stdio::null()).output().await?;
    if sql.status.success() {
        ui::ok("Chat and skills can run SQL");
        Ok(0)
    } else {
        let stderr = String::from_utf8_lossy(&sql.stderr);
        let why = stderr.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no error output");
        ui::warn(&format!(
            "Chat and skills cannot run SQL. `virtues query 'SELECT 1'` failed: {}",
            why.trim_start_matches("error: ")
        ));
        Ok(1)
    }
}

/// The embedding sidecar responding, and its GGUF on disk. `unit` names the
/// service and `logs` says where its log is. Returns the number of issues.
pub(crate) async fn check_embed(cfg: &InstallConfig, unit: &str, logs: &str) -> Result<u32> {
    let mut issues = 0;
    // The inference sidecar responding. /health returns 200 only once the
    // model is loaded, so this also catches a bad/missing GGUF. Model load
    // can take a few seconds after the service starts — retry briefly.
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()?;
    let port = 18181u16;
    let url = format!("http://127.0.0.1:{port}/health");
    let mut up = false;
    for _ in 0..10 {
        if matches!(client.get(&url).send().await, Ok(r) if r.status().is_success()) {
            up = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    if up {
        ui::ok(&format!("{unit} responding on :{port}"));
    } else {
        ui::warn(&format!("{unit} not responding on :{port} — {logs}"));
        issues += 1;
    }

    // The GGUF on disk.
    let p = cfg.models_dir().join(&cfg.embed_gguf);
    if p.is_file() {
        ui::ok(&format!("Model present: {}", cfg.embed_gguf));
    } else {
        ui::warn(&format!("Model missing: {} — re-run the installer", p.display()));
        issues += 1;
    }
    Ok(issues)
}

/// `virtues --version` on the installed binary. Returns the number of issues.
pub(crate) async fn check_binary(cfg: &InstallConfig) -> u32 {
    // Binary --version (now clean, observability init is skipped for
    // trivial subcommands in v0.1.1).
    let ver = Command::new(cfg.binary_path()).arg("--version").output().await;
    match ver {
        Ok(o) if o.status.success() => {
            let v = String::from_utf8_lossy(&o.stdout).trim().to_string();
            ui::ok(&format!("virtues binary OK: {v}"));
            0
        }
        _ => {
            ui::warn("virtues --version probe failed");
            1
        }
    }
}

/// Write `install.json` — the box's topology manifest, the single place that
/// records what shape this install is (which inference profile, which sidecar
/// units exist, where models live). `virtues upgrade`/`doctor` READ this
/// instead of sniffing unit files, so what-to-restart is declared, not
/// guessed (the guessing is what once restarted the wrong sidecars). Rewritten on every install run — the installer is the
/// only writer.
///
/// ## Why `units` lives here
///
/// Three consumers used to each keep their own idea of what an install
/// contains, and all three were wrong in different directions: `uninstall.rs`
/// carried a hardcoded unit list naming units long deleted, and `upgrade.rs`
/// restarted a different subset. So the installer, the thing that actually
/// creates the units, declares the full set once, and the others read it. A
/// unit that stops being installed stops being listed.
///
/// `platform` and `service_user` say which operating system and account the
/// server was set up with (core's `install_manifest`), and a platform's
/// [`Services`] say what its service manager runs.
pub fn write_install_manifest(
    cfg: &InstallConfig,
    mode: &InferenceMode,
    firewall: &[String],
    services: &Services,
) -> Result<()> {
    let profile = match mode {
        InferenceMode::Bundled => "bundled",
        InferenceMode::Manual { .. } => "manual",
    };

    let path = cfg.share_virtues_dir().join("install.json");
    let earlier = fs::read(&path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    // Firewall rules this installer opened, across reinstalls: a reinstall
    // finds its own earlier rules already open and adds nothing, so what the
    // last manifest claimed is kept.
    let mut firewall: Vec<String> = firewall.to_vec();
    if let Some(earlier) = earlier
        .as_ref()
        .and_then(|v| v.get("firewall").cloned())
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
    {
        for rule in earlier {
            if !firewall.contains(&rule) {
                firewall.push(rule);
            }
        }
    }

    let mut manifest = manifest_json(cfg, profile, &firewall, services);
    // Where each state location is, for root (core's `paths::STATE_LOCATIONS`
    // and `cli::storage`). The service account can write the env file, so a
    // location set there and not here is only reported, and the operator
    // moves it with `virtues storage set-path`. The one exception is in
    // `state_paths_json`.
    let env = read_private(&cfg.env_file_path())?;
    let state_paths = state_paths_json(cfg, earlier.as_ref(), env.as_deref());
    for line in env_location_warnings(&state_paths, env.as_deref()) {
        ui::warn(&line);
    }
    manifest["state_paths"] = state_paths;
    fs::write(&path, serde_json::to_vec_pretty(&manifest).expect("manifest serializes"))
        .with_context(|| format!("writing {}", path.display()))?;
    ui::ok(&format!("Wrote topology manifest → {}", path.display()));
    Ok(())
}

/// The state locations core lets the env file move, each with its folder
/// under the state root by default. Keep in step with core's
/// `paths::STATE_LOCATIONS`.
const STATE_LOCATIONS: &[(&str, &str)] = &[
    ("STORAGE_PATH", "lake"),
    ("VIRTUES_SKILL_STATE_DIR", "skills"),
    ("VIRTUES_BACKUP_RECIPIENT", "backup-recipient"),
    ("VIRTUES_BACKGROUNDS_DIR", "backgrounds"),
    ("VIRTUES_CODE_DIR", "code"),
    ("VIRTUES_MAPS_DIR", "maps"),
    ("VIRTUES_MODELS_DIR", "models"),
    ("VIRTUES_PAGE_CONVERSION_DIR", "page-conversion"),
    ("VIRTUES_PUBLICATIONS_DIR", "publications"),
];

/// The manifest's `state_paths`: for each location, the absolute path the
/// earlier manifest (`earlier`) recorded, so a re-run keeps what root
/// already trusts, or else its folder under the state root.
///
/// One exception takes a path from the env file (`env`): a Linux box whose
/// earlier manifest holds no locations at all, which is a box installed
/// before the manifest recorded them. Its operator may have moved the lake
/// by setting `STORAGE_PATH` there by hand, and the box runs on that today.
/// Writing the default over it would leave root looking at an empty folder.
/// Core's first update on such a box records the same values for the same
/// reason (`cli::storage`). The service user has sudo on Linux, so the env
/// file gains it nothing there. A Mac never takes one.
pub(crate) fn state_paths_json(cfg: &InstallConfig, earlier: Option<&serde_json::Value>, env: Option<&str>) -> serde_json::Value {
    let recorded = earlier.and_then(|m| m.get("state_paths")).and_then(|r| r.as_object()).filter(|r| !r.is_empty());
    let from_env = if cfg.platform == "linux" && earlier.is_some() && recorded.is_none() { env_locations(env) } else { Vec::new() };
    let mut out = serde_json::Map::new();
    for (key, name) in STATE_LOCATIONS {
        // A key renamed since: the old key's value, through the same test of
        // a finished move as core's `paths::moved_location`.
        let former = FORMER_STATE_LOCATIONS.iter().find(|(k, _, _)| k == key);
        let from_former = former.and_then(|(_, old_key, old_name)| {
            let v = recorded.and_then(|r| r.get(*old_key)).and_then(|v| v.as_str())?;
            Some(moved_location(Path::new(v), old_name, name))
        });
        let value = recorded
            .and_then(|r| r.get(*key))
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or(from_former)
            .or_else(|| from_env.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
            .filter(|v| Path::new(v).is_absolute())
            .unwrap_or_else(|| cfg.data_dir.join(name).display().to_string());
        out.insert(key.to_string(), serde_json::json!(value));
        // The old key stays as it was, for root in a binary from before the
        // rename, which a rollback starts.
        if let Some((_, old_key, _)) = former {
            if let Some(v) = recorded.and_then(|r| r.get(*old_key)) {
                out.insert(old_key.to_string(), v.clone());
            }
        }
    }
    serde_json::Value::Object(out)
}

/// State locations renamed since: (the key now, the key before, the folder's
/// name before). Keep in step with core's `paths::FORMER_STATE_LOCATIONS`.
// TODO(2026-11-30): drop in release B of agents/plan/applet-removal-plan.md.
const FORMER_STATE_LOCATIONS: &[(&str, &str, &str)] = &[("VIRTUES_SKILL_STATE_DIR", "VIRTUES_APPLET_STATE_DIR", "applets")];

/// `path`, or the folder beside it named `new` when `path` is named `old`, is
/// the link `old -> new`, and that folder exists: what a finished move leaves.
fn moved_location(path: &Path, old: &str, new: &str) -> String {
    if path.file_name().is_some_and(|n| n == old) && fs::read_link(path).is_ok_and(|t| t == Path::new(new)) {
        if let Some(moved) = path.parent().map(|p| p.join(new)).filter(|p| p.is_dir()) {
            return moved.display().to_string();
        }
    }
    path.display().to_string()
}

/// Move the writable skills folder from its name before the rename to
/// skills, `<data dir>/applets`, to `<data dir>/skills`, and leave the link
/// `applets -> skills` for a binary from before the rename. Core's
/// `skill-folders` repair does the same on an upgrade
/// (`cli/system_repairs.rs`); the installer does it first because it creates
/// `skills` and writes the env file and install.json under the new name.
///
/// A `skills` that is an empty folder, which an earlier run of an installer
/// may have made, is replaced. One that holds anything stops the install, so
/// two folders are never merged by guess.
pub(crate) fn move_skill_state(data_dir: &Path) -> Result<()> {
    let old = data_dir.join("applets");
    let new = data_dir.join("skills");
    let Ok(old_meta) = fs::symlink_metadata(&old) else {
        return Ok(());
    };
    if old_meta.file_type().is_symlink() && fs::read_link(&old).is_ok_and(|t| t == Path::new("skills")) {
        return Ok(());
    }
    if let Ok(meta) = fs::symlink_metadata(&new) {
        let empty = meta.is_dir() && fs::read_dir(&new).is_ok_and(|mut d| d.next().is_none());
        if !empty {
            anyhow::bail!(
                "both {} and {} exist. Move what you want to keep into {}, remove {}, and run the installer again",
                old.display(),
                new.display(),
                new.display(),
                old.display()
            );
        }
        fs::remove_dir(&new).with_context(|| format!("removing the empty {}", new.display()))?;
    }
    fs::rename(&old, &new).with_context(|| format!("moving {} to {}", old.display(), new.display()))?;
    std::os::unix::fs::symlink("skills", &old).with_context(|| format!("linking {} to skills", old.display()))?;
    {
        use std::os::unix::fs::MetadataExt;
        let _ = std::os::unix::fs::lchown(&old, Some(old_meta.uid()), Some(old_meta.gid()));
    }
    ui::ok(&format!("Moved {} to {}", old.display(), new.display()));
    Ok(())
}

/// Each state location the env file text sets to something, as `(key, value)`.
fn env_locations(env: Option<&str>) -> Vec<(&str, String)> {
    let mut out = Vec::new();
    for line in env.unwrap_or_default().lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim().trim_matches('"'));
        if !value.is_empty() && STATE_LOCATIONS.iter().any(|(k, _)| *k == key) {
            out.push((key, value.to_string()));
        }
    }
    // A key renamed since, set only under its old name, read through a
    // finished move.
    for (now, before, old_name) in FORMER_STATE_LOCATIONS {
        if !out.iter().any(|(k, _)| k == now) {
            if let Some((_, v)) = env_old_values(env).into_iter().find(|(k, _)| k == before) {
                let name = STATE_LOCATIONS.iter().find(|(k, _)| k == now).map_or(*old_name, |(_, n)| *n);
                out.push((now, moved_location(Path::new(v), old_name, name)));
            }
        }
    }
    out
}

/// Each `KEY=value` in the env file text with a value.
fn env_old_values(env: Option<&str>) -> Vec<(&str, &str)> {
    env.unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim().trim_matches('"')))
        .filter(|(_, v)| !v.is_empty())
        .collect()
}

/// A sentence for each location the env file (`env`) sets to something
/// other than what `state_paths` records. Root goes by `state_paths`, so
/// a box whose operator moved a location by hand in the env file needs it
/// moved again with `virtues storage set-path`, which records it for root.
pub(crate) fn env_location_warnings(state_paths: &serde_json::Value, env: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    for (key, value) in env_locations(env) {
        let Some(recorded) = state_paths.get(key).and_then(|v| v.as_str()) else { continue };
        if Path::new(&value) != Path::new(recorded) {
            out.push(format!(
                "The env file sets {key} to {value}, but install.json says {recorded}, so root uses {recorded}. \
                 If {value} is where it really is, run: sudo virtues storage set-path {key} {value}"
            ));
        }
    }
    out
}

/// The manifest's contents, which [`write_install_manifest`] writes.
pub(crate) fn manifest_json(cfg: &InstallConfig, profile: &str, firewall: &[String], services: &Services) -> serde_json::Value {
    let mut manifest = serde_json::json!({
        "profile": profile,
        "sidecars": services.sidecars,
        "units": services.units,
        "firewall": firewall,
        "data_dir": cfg.data_dir,
        "models_dir": cfg.models_dir(),
        "platform": cfg.platform,
        "service_user": cfg.service_user,
        "written_by": env!("CARGO_PKG_VERSION"),
    });
    if !services.extra_files.is_empty() {
        manifest["extra_files"] = serde_json::json!(services.extra_files);
    }
    if let Some(postgres) = &services.postgres {
        manifest["postgres"] = postgres.clone();
    }
    manifest
}

/// What a platform's service manager runs, for the install manifest.
pub struct Services {
    /// Every unit (systemd) or job label (launchd) the installer writes, in
    /// the order a teardown should stop them: the server first, then what
    /// the server depends on.
    pub units: Vec<String>,
    /// The inference sidecars among `units`.
    pub sidecars: Vec<String>,
    /// Files outside `/etc/systemd/system` that exist only because the
    /// installer put them there, which uninstall removes after stopping
    /// `units`.
    pub extra_files: Vec<String>,
    /// The manifest's `postgres` object, for the bundled Postgres
    /// (`postgres::manifest_entry`). `None` is the distro's.
    pub postgres: Option<serde_json::Value>,
}

/// The systemd units a Linux install writes: `virtues`, the embedding
/// sidecar when search runs on this machine's CPU, and the bundled Postgres
/// last, since the others depend on it.
pub fn systemd_units(cfg: &InstallConfig, mode: &InferenceMode) -> Services {
    let sidecars: Vec<String> = match mode {
        InferenceMode::Bundled => vec!["virtues-embed".to_string()],
        InferenceMode::Manual { .. } => Vec::new(),
    };
    let mut units = vec!["virtues".to_string()];
    units.extend(sidecars.iter().cloned());
    let postgres = (cfg.postgres == PostgresSource::Bundled).then(|| {
        units.push(BUNDLED_POSTGRES_UNIT.to_string());
        pg::manifest_entry(cfg, BUNDLED_POSTGRES_UNIT)
    });
    Services { units, sidecars, extra_files: Vec::new(), postgres }
}

/// One-time rescue: move authored applets out of the shipped tree.
///
/// Before the state root existed, chat-authored applets were written into
/// `<share>/virtues/{applets,actions}/user/` — inside the tree the installer
/// replaces on every release. Boxes built that way still have them there, and
/// leaving them puts user data one slot-flip away from being displaced.
///
/// Runs as root, which is what makes it possible at all: the shipped tree is
/// root-owned, so virtues-core (running as `virtues`) cannot move anything out
/// of it itself. Merges rather than clobbers, and never overwrites something
/// already in the state root — a slug present in both means the state copy is
/// the live one.
///
/// REMOVE AFTER: every box installed before 2026-07-21 (when the state root
/// arrived) has run an installer that includes this. Then delete this function
/// and its call.
fn migrate_skills_out_of_shipped_tree(cfg: &InstallConfig) -> Result<()> {
    let dest_root = cfg.skill_state_dir().join("user");
    let mut moved = 0usize;

    for legacy_parent in ["applets", "actions"] {
        let src_root = cfg.share_virtues_dir().join(legacy_parent).join("user");
        if !src_root.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&src_root)
            .with_context(|| format!("reading {}", src_root.display()))?
            .flatten()
        {
            let src = entry.path();
            if !src.is_dir() {
                continue;
            }
            let dest = dest_root.join(entry.file_name());
            if dest.exists() {
                ui::warn(&format!(
                    "applet {} already present in the state dir — leaving the copy at {} alone",
                    dest.display(),
                    src.display()
                ));
                continue;
            }
            fs::create_dir_all(&dest_root)
                .with_context(|| format!("creating {}", dest_root.display()))?;
            fs::rename(&src, &dest)
                .with_context(|| format!("moving {} -> {}", src.display(), dest.display()))?;
            moved += 1;
        }
        // Only removes the now-empty `user/` shell; a non-empty one (something
        // was skipped above) is left for the operator to look at.
        let _ = fs::remove_dir(&src_root);
    }

    if moved > 0 {
        ui::ok(&format!(
            "Moved {moved} authored applet(s) into {}",
            dest_root.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    /// The units take their command lines from the arguments the launchd
    /// plists also use. This pins the lines a Linux box runs.
    #[test]
    fn the_systemd_units_keep_their_command_lines() {
        let embed = embed_unit(
            Path::new("/usr/local/bin/llama-server"),
            Path::new("/var/lib/virtues/models/embeddinggemma-2-Q8_0.gguf"),
            "",
        );
        assert!(embed.contains(
            "\nExecStart=/usr/local/bin/llama-server --embedding --pooling mean -m \
             /var/lib/virtues/models/embeddinggemma-2-Q8_0.gguf --host 127.0.0.1 --port 18181 \
             -c 2048 -b 2048 -ub 2048 -np 1 --cache-ram 0 -ngl 0\nRestart=on-failure\n"
        ));
        let grouped = embed_unit(Path::new("/b"), Path::new("/m.gguf"), "SupplementaryGroups=video\n");
        assert!(grouped.contains("\nSupplementaryGroups=video\nExecStart=/b --embedding"));

        let mut cfg = InstallConfig::at(
            &<crate::platform::linux::Linux as crate::platform::Platform>::LAYOUT,
            "/usr/local".into(),
            "/var/lib/virtues".into(),
        );
        let server = server_unit(&cfg);
        assert!(server.contains("\nExecStart=/usr/local/bin/virtues server --host [::] --port 8000\n"));
        assert!(server.contains("\nRequiresMountsFor=/var/lib/virtues\n"));
        assert!(server.contains("\nAfter=virtues-postgres.service network-online.target\nWants=virtues-postgres.service network-online.target\n"));
        assert!(server.contains(
            "\nExecStartPre=/bin/sh -c 'until /usr/local/share/virtues/postgres/18/bin/pg_isready -h /var/lib/virtues-postgres/run \
             -d virtues -U virtues -t 1 >/dev/null 2>&1; do sleep 1; done'\n"
        ));
        assert!(!server.contains("__"), "every placeholder is filled");
        assert!(!embed.contains("__"), "every placeholder is filled");

        // A box on the distro's Postgres keeps the lines it always had.
        cfg.postgres = PostgresSource::Distro;
        let server = server_unit(&cfg);
        assert!(server.contains("\nAfter=postgresql.service network-online.target\nWants=postgresql.service network-online.target\n"));
        assert!(server.contains(
            "\nExecStartPre=/bin/sh -c 'until pg_isready -h /var/run/postgresql -d virtues -U virtues -t 1 \
             >/dev/null 2>&1; do sleep 1; done'\n"
        ));
        assert!(!server.contains("__"));
    }

    /// The whole manifest a new Linux install writes, and the one a distro
    /// box writes, which differs from what it wrote before only by
    /// `platform` and `service_user`.
    #[test]
    fn the_manifest_records_the_bundled_postgres() {
        let mut cfg = InstallConfig::at(
            &<crate::platform::linux::Linux as crate::platform::Platform>::LAYOUT,
            "/usr/local".into(),
            "/var/lib/virtues".into(),
        );
        let mut manifest = manifest_json(&cfg, "bundled", &[], &systemd_units(&cfg, &InferenceMode::Bundled));
        manifest["written_by"] = "x".into();
        assert_eq!(
            manifest,
            serde_json::json!({
                "profile": "bundled",
                "sidecars": ["virtues-embed"],
                "units": ["virtues", "virtues-embed", "virtues-postgres"],
                "firewall": [],
                "data_dir": "/var/lib/virtues",
                "models_dir": "/var/lib/virtues/models",
                "platform": "linux",
                "service_user": "virtues",
                "written_by": "x",
                "postgres": {
                    "bundled": true,
                    "bin_dir": "/usr/local/share/virtues/postgres/18/bin",
                    "data_dir": "/var/lib/virtues-postgres/data",
                    "socket_dir": "/var/lib/virtues-postgres/run",
                    "os_user": "virtues-postgres",
                    "root": "/var/lib/virtues-postgres",
                    "unit": "virtues-postgres",
                },
            })
        );

        cfg.postgres = PostgresSource::Distro;
        let manifest = manifest_json(&cfg, "bundled", &[], &systemd_units(&cfg, &InferenceMode::Bundled));
        assert!(manifest.get("postgres").is_none(), "no object means the distro's Postgres");
        assert!(manifest.get("extra_files").is_none());
    }

    #[test]
    fn the_manifest_keeps_the_locations_root_already_recorded() {
        let cfg = InstallConfig::at(
            &<crate::platform::linux::Linux as crate::platform::Platform>::LAYOUT,
            "/usr/local".into(),
            "/var/lib/virtues".into(),
        );
        let fresh = state_paths_json(&cfg, None, None);
        assert_eq!(fresh["STORAGE_PATH"], "/var/lib/virtues/lake");
        assert_eq!(fresh["VIRTUES_MODELS_DIR"], "/var/lib/virtues/models");
        assert_eq!(fresh.as_object().unwrap().len(), STATE_LOCATIONS.len());

        let earlier = serde_json::json!({
            "state_paths": { "STORAGE_PATH": "/mnt/archive/lake", "VIRTUES_MAPS_DIR": "maps" },
        });
        let rerun = state_paths_json(&cfg, Some(&earlier), Some("STORAGE_PATH=/mnt/other/lake\nVIRTUES_CODE_DIR=/mnt/other/code\n"));
        assert_eq!(rerun["STORAGE_PATH"], "/mnt/archive/lake", "the recorded lake is kept");
        assert_eq!(rerun["VIRTUES_MAPS_DIR"], "/var/lib/virtues/maps", "a relative value is not a location");
        assert_eq!(rerun["VIRTUES_CODE_DIR"], "/var/lib/virtues/code", "a missing key is the default, whatever the env file says");
        assert_eq!(state_paths_json(&cfg, Some(&serde_json::json!({})), None), fresh, "an older manifest has no locations");
    }

    /// The service account can write the env file, so a location set there
    /// never reaches the manifest. It only produces a warning.
    #[test]
    fn the_manifest_never_takes_a_location_from_the_env_file() {
        let cfg = InstallConfig::at(
            &<crate::platform::linux::Linux as crate::platform::Platform>::LAYOUT,
            "/usr/local".into(),
            "/var/lib/virtues".into(),
        );
        let env = "# Generated\nSTORAGE_PATH=\"/mnt/archive/lake\"\nVIRTUES_CODE_DIR=\nVIRTUES_MODELS_DIR=/var/lib/virtues/models\nPORT=8000\n";
        let paths = state_paths_json(&cfg, None, Some(env));
        assert_eq!(paths["STORAGE_PATH"], "/var/lib/virtues/lake", "the env file's lake is not copied");

        let warnings = env_location_warnings(&paths, Some(env));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("sudo virtues storage set-path STORAGE_PATH /mnt/archive/lake"), "{}", warnings[0]);
        assert!(env_location_warnings(&paths, None).is_empty());
    }

    /// A Linux box installed before the manifest recorded locations keeps a
    /// lake its operator moved by hand. A Mac takes nothing from the env file.
    /// The skills folder moves from `applets` once, leaving a link, and a
    /// re-run over it changes nothing. A `skills` with contents stops it.
    #[test]
    fn the_skills_state_folder_moves_once() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("applets/user/tides")).unwrap();
        fs::create_dir_all(d.path().join("skills")).unwrap();
        move_skill_state(d.path()).unwrap();
        assert!(d.path().join("skills/user/tides").is_dir());
        assert_eq!(fs::read_link(d.path().join("applets")).unwrap(), Path::new("skills"));
        move_skill_state(d.path()).unwrap();
        assert!(d.path().join("skills/user/tides").is_dir());

        let e = tempfile::tempdir().unwrap();
        fs::create_dir_all(e.path().join("applets")).unwrap();
        fs::create_dir_all(e.path().join("skills/kept")).unwrap();
        assert!(move_skill_state(e.path()).is_err());
        move_skill_state(tempfile::tempdir().unwrap().path()).unwrap();
    }

    /// A re-run keeps a skills folder the env file names under the old key,
    /// in the env file and in install.json, and an old key at its default
    /// gives the new default.
    #[test]
    fn a_rerun_keeps_a_chosen_skills_folder() {
        let cfg = InstallConfig::at(
            &<crate::platform::linux::Linux as crate::platform::Platform>::LAYOUT,
            "/usr/local".into(),
            "/var/lib/virtues".into(),
        );
        let env = "VIRTUES_APPLET_STATE_DIR=/mnt/disk/my-skills\n";
        let older = serde_json::json!({ "profile": "bundled" });
        let paths = state_paths_json(&cfg, Some(&older), Some(env));
        assert_eq!(paths["VIRTUES_SKILL_STATE_DIR"], "/mnt/disk/my-skills");
        assert!(env_location_warnings(&paths, Some(env)).is_empty());
    }

    /// install.json takes the skills folder from the old key, follows a
    /// finished move, and keeps the old key for a binary from before it.
    #[test]
    fn the_skills_location_comes_from_the_old_key() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().to_path_buf();
        let cfg = InstallConfig::at(&<crate::platform::linux::Linux as crate::platform::Platform>::LAYOUT, "/usr/local".into(), root.clone());
        let old = root.join("applets").display().to_string();
        let earlier = serde_json::json!({ "state_paths": { "VIRTUES_APPLET_STATE_DIR": old } });
        fs::create_dir_all(root.join("applets")).unwrap();
        let paths = state_paths_json(&cfg, Some(&earlier), None);
        assert_eq!(paths["VIRTUES_SKILL_STATE_DIR"], serde_json::json!(old), "not moved yet");
        assert_eq!(paths["VIRTUES_APPLET_STATE_DIR"], serde_json::json!(old));
        move_skill_state(&root).unwrap();
        let paths = state_paths_json(&cfg, Some(&earlier), None);
        assert_eq!(paths["VIRTUES_SKILL_STATE_DIR"], serde_json::json!(root.join("skills").display().to_string()));
        assert_eq!(paths["VIRTUES_APPLET_STATE_DIR"], serde_json::json!(old));
        let fresh = state_paths_json(&cfg, None, None);
        assert_eq!(fresh["VIRTUES_SKILL_STATE_DIR"], serde_json::json!(root.join("skills").display().to_string()));
        assert!(fresh.get("VIRTUES_APPLET_STATE_DIR").is_none());
    }

    #[test]
    fn an_older_linux_box_keeps_the_lake_its_env_file_names() {
        let linux = InstallConfig::at(
            &<crate::platform::linux::Linux as crate::platform::Platform>::LAYOUT,
            "/usr/local".into(),
            "/var/lib/virtues".into(),
        );
        let env = "STORAGE_PATH=\"/mnt/archive/lake\"\nVIRTUES_MAPS_DIR=maps\n";
        let older = serde_json::json!({ "profile": "bundled" });
        let paths = state_paths_json(&linux, Some(&older), Some(env));
        assert_eq!(paths["STORAGE_PATH"], "/mnt/archive/lake");
        assert_eq!(paths["VIRTUES_MAPS_DIR"], "/var/lib/virtues/maps", "a relative value is not a location");
        assert_eq!(paths["VIRTUES_CODE_DIR"], "/var/lib/virtues/code");
        assert!(env_location_warnings(&paths, Some(env)).iter().all(|w| !w.contains("STORAGE_PATH")));

        let mac = InstallConfig::at(
            &<crate::platform::macos::MacOs as crate::platform::Platform>::LAYOUT,
            "/usr/local".into(),
            "/usr/local/var/virtues".into(),
        );
        let paths = state_paths_json(&mac, Some(&older), Some(env));
        assert_eq!(paths["STORAGE_PATH"], "/usr/local/var/virtues/lake");
    }

    #[test]
    fn the_bundled_postgres_runs_as_its_own_account_before_the_server() {
        let cfg = InstallConfig::at(
            &<crate::platform::linux::Linux as crate::platform::Platform>::LAYOUT,
            "/usr/local".into(),
            "/var/lib/virtues".into(),
        );
        let unit = postgres_unit(&cfg);
        assert!(unit.contains("\nUser=virtues-postgres\nGroup=virtues-postgres\n"));
        assert!(unit.contains("\nBefore=virtues.service\n"));
        assert!(unit.contains(
            "\nExecStart=/usr/local/share/virtues/postgres/18/bin/postgres -D /var/lib/virtues-postgres/data \
             -k /var/lib/virtues-postgres/run -c listen_addresses=\n"
        ));
        assert!(unit.contains("\nRequiresMountsFor=/var/lib/virtues-postgres\n"));
        assert!(unit.contains("\nKillSignal=SIGINT\n"));
        assert!(!unit.contains("__"));

        let bundled = systemd_units(&cfg, &InferenceMode::Bundled);
        assert_eq!(bundled.units, ["virtues", "virtues-embed", "virtues-postgres"]);
        assert_eq!(bundled.postgres.as_ref().unwrap()["unit"], "virtues-postgres");
        let mut distro = cfg;
        distro.postgres = PostgresSource::Distro;
        let distro = systemd_units(&distro, &InferenceMode::Bundled);
        assert_eq!(distro.units, ["virtues", "virtues-embed"], "a distro box's units are the ones it always had");
        assert!(distro.postgres.is_none());
    }
}
