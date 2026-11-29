//! Virtues installer — single-binary first-boot bootstrap.
//!
//! Architecture:
//!
//!   curl virtues.com/sh | sh        ← Caddy 302 → bootstrap.sh
//!         ↓
//!   bootstrap.sh                     ← tiny POSIX sh: detects OS + arch, fetches us
//!         ↓
//!   virtues-installer                ← this binary: real TUI install flow
//!         ↓
//!   virtues pair --no-wait           ← the pairing code, printed at the end
//!
//! Why a binary instead of bash:
//!
//!   - Real TUI (cliclack rail-connected prompts) instead of a stream of
//!     disjoint dialog boxes.
//!   - Real progress bars for slow steps (GGUF model downloads, binary
//!     download) that stream live throughput instead of "spinning ⠋".
//!   - Themed copy in brand voice without escape-character gymnastics.
//!   - Real types + error handling instead of `set -euo pipefail` prayer.
//!   - Reusable: the same binary backs `virtues upgrade` later.
//!
//! Everything that mutates the host (apt install, systemctl, createdb)
//! is a shell-out to the underlying CLI. We're an orchestration layer,
//! not a re-implementation of apt.
//!
//! `flow.rs` takes the same steps on every platform; `platform/` holds what
//! each operating system does for them (Linux and macOS).

mod accel;
mod brand;
mod config;
mod download;
mod flow;
mod install;
mod mode;
mod platform;
mod preflight;
mod steps;
mod storage;
mod ui;

use anyhow::{anyhow, Result};
use clap::Parser;

use platform::{linux::Linux, macos::MacOs};

#[derive(Debug, Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    #[arg(long, value_name = "vX.Y.Z")]
    version: Option<String>,
    #[arg(long)]
    dry_run: bool,
    /// Accepted and ignored. The install ends with a pairing code and no
    /// longer runs `virtues init`, and scripts written before that pass it.
    #[arg(long, hide = true)]
    #[allow(dead_code)]
    no_init: bool,
    /// This machine is a dedicated server: also turn on automatic security
    /// updates, open the firewall for devices on the network, and set a
    /// UTF-8 system locale (Linux). Without it the install prints each as
    /// advice and leaves the system's settings as they are.
    #[arg(long)]
    appliance: bool,
    /// Install from the release assets in this folder, under the names the
    /// release gives them, instead of downloading them.
    #[arg(long, value_name = "DIR")]
    artifacts: Option<std::path::PathBuf>,
    /// For an install the Virtues app starts on this Mac: no prompts, LOGIN
    /// joins the console group, and the last stdout line is
    /// `VIRTUES_PAIR <json>` with a pairing code.
    #[arg(long, value_name = "LOGIN")]
    from_app: Option<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Install the ring CryptoProvider as the process-wide default. Without
    // this, `reqwest::Client::new()` panics on first use because rustls
    // 0.23 (transitively via reqwest's rustls-tls-no-provider feature)
    // requires the provider to be installed before any TLS work. Mirrors
    // the fix in virtues-core and atlas main.rs.
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("install rustls ring CryptoProvider");

    let cli = Cli::parse();

    if cli.from_app.is_some() && std::env::consts::OS != "macos" {
        ui::die("Only the Mac app starts an install with --from-app, and this isn't a Mac. Nothing was changed.");
    }
    if let Some(dir) = cli.artifacts.as_deref().filter(|d| !d.is_dir()) {
        ui::die(&format!(
            "--artifacts names {}, which isn't a folder. Nothing was changed.",
            dir.display()
        ));
    }

    if !nix_check_root() {
        ui::die("virtues-installer must run as root. Re-run with sudo.");
    }

    brand::print_header();

    let config = flow::Config {
        version: cli.version,
        dry_run: cli.dry_run,
        appliance: cli.appliance,
        artifacts: cli.artifacts,
        from_app: cli.from_app,
    };
    let outcome = match std::env::consts::OS {
        "linux" => flow::run::<Linux>(config).await,
        "macos" => flow::run::<MacOs>(config).await,
        other => Err(anyhow!(
            "Virtues installs on Linux and on Macs with Apple silicon, and this machine runs {other}. \
             Nothing was changed."
        )),
    };

    match outcome {
        Ok(_) => Ok(()),
        Err(e) => ui::die(&format!("{e:#}")),
    }
}

fn nix_check_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}
