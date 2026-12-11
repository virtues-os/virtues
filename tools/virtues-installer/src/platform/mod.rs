//! The install's steps, as each platform carries them out.
//!
//! `flow::run` takes the same steps in the same order on every platform and
//! calls a [`Platform`] backend for each one. A backend decides how:
//!
//! - [`linux::Linux`]: apt or dnf, systemd, useradd and sudoers, and with
//!   `--appliance` unattended-upgrades, the firewall and the locale. Its
//!   steps live in `install.rs`, `preflight.rs`, `storage.rs` and
//!   `download.rs`.
//! - [`macos::MacOs`]: Apple silicon, launchd, a `_virtues` account made
//!   with dscl, and the Postgres the darwin release bundles. Its
//!   LaunchDaemon plists are in `launchd.rs`.
//!
//! Windows will be a third backend.
//!
//! The server advertises itself on the network on every platform
//! (core's `server::presence`), so no backend installs an mDNS service.
//!
//! The operating system's policy for a dedicated server (automatic security
//! updates, firewall rules, the system locale) is set only with
//! `--appliance` (`InstallConfig::appliance`). Without it a backend prints
//! one line of advice for each and changes nothing, so a re-run without the
//! flag leaves what an earlier run set as it is.
//!
//! Pre-flight changes nothing beyond apt's package lists on Linux, and every
//! later step may change the machine. So a refusal in [`Platform::preflight`]
//! leaves the machine as it was.

use std::path::Path;

use anyhow::Result;

use crate::config::InstallConfig;
use crate::mode::{InferenceMode, ValidationReport};

pub(crate) mod launchd;
pub(crate) mod linux;
pub(crate) mod macos;
pub(crate) mod postgres;
pub(crate) mod shell;

/// Where a platform installs, and the account its services run as.
pub(crate) struct Layout {
    /// `std::env::consts::OS`, which the install manifest records as
    /// `platform` (core's `install_manifest::Platform`).
    pub platform: &'static str,
    /// Binaries, the web app, and the release slots in `share/virtues/releases`.
    pub prefix: &'static str,
    /// The state root: the env file, the lake, models and authored skills.
    pub data_dir: &'static str,
    /// The account the server and its sidecars run as.
    pub service_user: &'static str,
    /// The account the bundled Postgres runs as, never the server's, so the
    /// server cannot change its own database's access rules.
    pub postgres_user: &'static str,
    /// The bundled Postgres's own root, outside the server's state root: the
    /// cluster in `data`, the socket in `run` (`platform::postgres`).
    pub postgres_root: &'static str,
}

/// One platform's way of carrying out each install step. `flow::run` calls
/// these in the order they are declared here.
pub(crate) trait Platform: Sized {
    const LAYOUT: Layout;

    /// Identify the host. Changes nothing. It may refuse a host this backend
    /// cannot install on, and [`Platform::preflight`] refuses the rest (the
    /// macOS backend checks the chip and the macOS version there).
    fn detect() -> Result<Self>;

    /// What a real run would change, one line each, for `--dry-run`.
    fn dry_run_plan(&self, cfg: &InstallConfig) -> Vec<String>;

    /// Checks before anything is installed. Refuses what would stop the
    /// install partway, and warns about the rest. It also decides where
    /// Postgres comes from (`cfg.postgres`), which needs the machine as it is
    /// before anything changes.
    async fn preflight(&mut self, cfg: &mut InstallConfig) -> Result<()>;

    /// Postgres 18 with pgvector, and the system tools and libraries the
    /// server and its sidecars need. A platform whose Postgres comes with our
    /// release resolves the release tag here, into `cfg.pinned_version`, so
    /// the server tarball comes from the same release.
    async fn install_packages(&self, cfg: &mut InstallConfig) -> Result<()>;

    /// Automatic security updates for the operating system, which a Virtues
    /// release does not carry. With `--appliance` only.
    async fn enable_updates(&self, cfg: &InstallConfig) -> Result<()>;

    /// The hostname and, with `--appliance`, the firewall. Returns the
    /// firewall rules it opened, which the install manifest records so that
    /// uninstall closes exactly those. A firewall that allows programs
    /// rather than ports (macOS) is set in `configure_server` instead, once
    /// the server binary is on disk.
    async fn configure_network(&self, cfg: &InstallConfig) -> Result<Vec<String>>;

    /// The service account, and the state root it owns.
    async fn create_service_user(&self, cfg: &InstallConfig) -> Result<()>;

    /// The Postgres roles, database and extensions the server needs.
    async fn provision_database(&self, cfg: &InstallConfig) -> Result<()>;

    /// Put the release on disk: the server tarball into its slot, then the
    /// search model with the sidecar that serves it, then libpdfium. All of it
    /// comes from our own releases, so a platform with no release stops here.
    async fn install_release(&self, cfg: &mut InstallConfig, inference: &InferenceMode) -> Result<()>;

    /// The install manifest, the env file, and `virtues bringup`, which runs
    /// the migrations and creates the server's identity.
    async fn configure_server(
        &self,
        cfg: &InstallConfig,
        inference: &InferenceMode,
        validation: Option<&ValidationReport>,
        firewall: &[String],
    ) -> Result<()>;

    /// Register the server with the service manager and start it on the
    /// binary that was just installed.
    async fn register_services(&self, cfg: &InstallConfig, inference: &InferenceMode) -> Result<()>;

    /// Post-install checks. Returns how many of them found a problem.
    async fn verify(&self, cfg: &InstallConfig, inference: &InferenceMode) -> Result<u32>;

    /// For an install the desktop app started (`--from-app`): a one-time
    /// pairing code from the running server, as the one JSON object
    /// `virtues pair --no-wait --json` prints.
    async fn pair_for_app(&self, _cfg: &InstallConfig) -> Result<String> {
        anyhow::bail!("Only the Mac app starts an install with --from-app, and this isn't a Mac. Nothing was changed.")
    }

    /// The end of every other install: `virtues pair --no-wait` as the
    /// service account, printing the code, the server's addresses and the QR
    /// code straight to this terminal.
    async fn print_pairing(&self, cfg: &InstallConfig) -> Result<()> {
        let argv = pair_argv(cfg, &["pair", "--no-wait"]);
        let status = shell::as_user(cfg.service_user, &cfg.data_dir, &argv)
            .stdin(std::process::Stdio::null())
            .status()
            .await?;
        anyhow::ensure!(status.success(), "`virtues pair` didn't give a pairing code ({status})");
        Ok(())
    }
}

/// `virtues <args>` for the service account, with the env file loaded first
/// (launchd gives a process none of it, and sudo clears the rest) and the
/// wordmark left out, since the installer already printed it.
pub(crate) fn pair_argv(cfg: &InstallConfig, args: &[&str]) -> Vec<String> {
    let mut exec = vec![shell::sh_quote(&cfg.binary_path().display().to_string())];
    exec.extend(args.iter().map(|a| shell::sh_quote(a)));
    shell::shell_argv(&format!(
        "set -a; . {}; set +a; export VIRTUES_NO_BANNER=1; exec {}",
        shell::sh_quote(&cfg.env_file_path().display().to_string()),
        exec.join(" "),
    ))
}

/// The server's arguments after the binary, the same under systemd and
/// launchd. Port 8000 is the one pairing, the apps and mDNS use.
pub(crate) const SERVER_ARGS: [&str; 5] = ["server", "--host", "[::]", "--port", "8000"];

/// The embedding sidecar's arguments after the `llama-server` binary, the
/// same under systemd and launchd. It listens on loopback only.
///
/// Flags:
/// - **`-ngl 0` (CPU).** EmbeddingGemma's activations can't run fp16, so fp16
///   GPU paths force fp32 and are *slower than CPU* (and CPU is fine for
///   background embedding). `--pooling mean` is EmbeddingGemma's pooling.
/// - `-c/-b/-ub 2048` right-sizes context. The model does longer, but our
///   chunks are ≤512 tok, so 2048 is ample and 8K would just bloat KV +
///   compute buffers (~0.5 GB) for unused reach.
/// - `-np 1`: single-tenant box; 1 slot vs the auto-4 saves ~0.9 GB of
///   per-slot buffers (the bigger memory win). Concurrent requests queue,
///   which is fine here.
/// - `--cache-ram 0`: disables the prompt cache (an up-to-8 GB reservation)
///   — useless for embedding, where every input is unique.
///
/// Together these shrink the sidecar's buffers by about 1.5 GB. With
/// embeddinggemma-2 its cgroup measured about 1.9 GB during a backfill; the
/// unit's memory ceiling sits above that (`EMBED_UNIT_TEMPLATE`). Core's
/// `cli::model_set::embed_unit_on` writes the same flags when it moves a box
/// to a new model, and must match.
pub(crate) fn embed_sidecar_args(model: &Path) -> Vec<String> {
    let model = model.display().to_string();
    [
        "--embedding", "--pooling", "mean", "-m", &model, "--host", "127.0.0.1", "--port", "18181",
        "-c", "2048", "-b", "2048", "-ub", "2048", "-np", "1", "--cache-ram", "0", "-ngl", "0",
    ]
    .map(String::from)
    .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The end of an install runs `virtues pair` with the env file loaded, as
    /// valid sh, on both platforms.
    #[test]
    fn the_pairing_code_comes_from_virtues_pair_with_the_env_loaded() {
        let cfg = InstallConfig::at(&linux::Linux::LAYOUT, "/usr/local".into(), "/var/lib/virtues".into());
        let argv = pair_argv(&cfg, &["pair", "--no-wait"]);
        assert_eq!(
            argv,
            [
                "/bin/sh",
                "-c",
                "set -a; . '/var/lib/virtues/virtues.env'; set +a; export VIRTUES_NO_BANNER=1; \
                 exec '/usr/local/bin/virtues' 'pair' '--no-wait'"
            ]
        );
        let parsed = std::process::Command::new("/bin/sh").arg("-n").arg("-c").arg(&argv[2]).status();
        assert!(parsed.unwrap().success());
        assert!(!argv[2].contains(" init"), "the install no longer runs virtues init");
    }
}
