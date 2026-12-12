//! Top-level install orchestration, the same on every platform.
//!
//! Pipeline:
//!
//!     pre-flight  →  installing  →  configuring  →  verifying  →  handoff
//!
//! Each phase prints `∴ <Phase>` and runs its steps. What a step does on this
//! operating system is the [`Platform`] backend's job (`platform/`); the
//! order of the steps, the inference choice and the handoff live here.
//! Failures bubble up with full anyhow context so the user sees what actually
//! went wrong. Every install ends with a pairing code, as `virtues pair`
//! prints it, and one line saying where to enter it. The rest of setup
//! (the owner's name, the AI) happens in the app's Setup once it pairs.
//! `virtues init` stays a command for whoever wants it, and the install no
//! longer runs it.

use anyhow::Result;

use crate::config::InstallConfig;
use crate::mode::{self, InferenceMode};
use crate::platform::Platform;
use crate::ui;

pub struct Config {
    pub version: Option<String>,
    pub dry_run: bool,
    /// `--appliance` ([`InstallConfig::appliance`]).
    pub appliance: bool,
    /// Read the release assets from this folder instead of downloading them.
    pub artifacts: Option<std::path::PathBuf>,
    /// The desktop app started this install for this login (`--from-app`):
    /// no prompts, and the pairing code as one line the app reads.
    pub from_app: Option<String>,
}

/// The one stdout line an install started with `--from-app` ends with:
/// `VIRTUES_PAIR ` and the JSON object `virtues pair --no-wait --json`
/// printed, on one line. The app reads the code and addresses from it.
pub(crate) fn pair_line(json: &str) -> String {
    format!("VIRTUES_PAIR {json}")
}

/// Whether a release tag names an early build: the rolling `edge`, or a
/// version with a prerelease part, as in `v0.2.0-staging.17`.
pub(crate) fn early_tag(tag: &str) -> bool {
    tag == "edge" || tag.trim_start_matches('v').contains('-')
}

/// A server installed from an early build follows early builds, so it gets
/// the next one. Without this it would follow releases and stay on the build
/// it was installed from until a release passed it. A server that already
/// has a channel keeps it: a re-install must not undo the owner's choice.
/// Failing here leaves a working server on the released channel, so it warns
/// and the install goes on.
async fn follow_early_builds(cfg: &InstallConfig) {
    let early = cfg.pinned_version.as_deref().is_some_and(early_tag);
    if !early || cfg.data_dir.join("channel").exists() {
        return;
    }
    let argv = crate::platform::pair_argv(cfg, &["channel", "prerelease"]);
    let set = crate::platform::shell::as_user(cfg.service_user, &cfg.data_dir, &argv)
        .stdin(std::process::Stdio::null())
        .output()
        .await;
    match set {
        Ok(out) if out.status.success() => ui::ok(
            "This server follows early builds, like the one it was installed from. \
             `virtues channel stable` changes that.",
        ),
        _ => ui::warn(
            "Couldn't set this server to follow early builds, so it follows releases. \
             Run `sudo virtues channel prerelease` to change that.",
        ),
    }
}

pub async fn run<P: Platform>(cli: Config) -> Result<()> {
    // ─── Intro ──────────────────────────────────────────────────────────
    // One sentence so the user knows where this ends: the installer sets up
    // the box, then the desktop app completes setup via a short code.
    println!("  Installing Virtues on this machine. At the end you'll connect");
    println!("  the desktop app (virtues.com/downloads) to finish setup.");
    println!();

    // ─── Pre-flight ─────────────────────────────────────────────────────
    ui::section("Pre-flight");
    let mut platform = P::detect()?;
    let mut cfg = InstallConfig::recommended_defaults(&P::LAYOUT);
    cfg.pinned_version = cli.version.clone();
    cfg.artifacts_dir = cli.artifacts.clone();
    cfg.app_login = cli.from_app.clone();
    cfg.appliance = cli.appliance;
    platform.preflight(&mut cfg).await?;

    if cli.dry_run {
        ui::skip("dry-run — system would be modified by the following steps");
        for line in platform.dry_run_plan(&cfg) {
            ui::skip(&line);
        }
        return Ok(());
    }

    // ─── Inference mode ─────────────────────────────────────────────────
    // Resolved (and, for manual, validated) BEFORE anything mutates the
    // system: a user whose endpoint is broken should learn that before we
    // start installing packages, not after.
    ui::section("Inference");
    let inference = InferenceMode::resolve(&cfg.env_file_path(), cli.from_app.is_none())?;
    let validation = match &inference {
        // Bundled provisions our own local sidecar — nothing to validate (we
        // control the endpoint).
        InferenceMode::Bundled => None,
        InferenceMode::Manual { embed_url, embed_model } => {
            match mode::validate_manual(embed_url, embed_model).await {
                Ok(report) => Some(report),
                // A re-run that keeps the owner's own server: its settings are
                // already in the env file, and the merge leaves them as they
                // are. The server being down is often why the installer is
                // being re-run, so it must not stop the install.
                Err(e)
                    if std::env::var("VIRTUES_INFERENCE").is_err()
                        && mode::own_server(&cfg.env_file_path()).is_some() =>
                {
                    ui::warn(&format!(
                        "Your embedding server isn't answering ({e:#}). The install goes on and keeps it, \
                         and search by meaning works again once it answers. To use this machine's CPU \
                         instead, run `virtues configure-inference --recommended` afterwards."
                    ));
                    None
                }
                Err(e) => return Err(e),
            }
        }
    };

    // ─── System packages ────────────────────────────────────────────────
    ui::section("System packages");
    platform.install_packages(&mut cfg).await?;
    platform.enable_updates(&cfg).await?;
    let firewall = platform.configure_network(&cfg).await?;
    platform.create_service_user(&cfg).await?;
    platform.provision_database(&cfg).await?;

    // ─── Virtues ────────────────────────────────────────────────────────
    ui::section("Virtues");
    platform.install_release(&mut cfg, &inference).await?;
    platform.configure_server(&cfg, &inference, validation.as_ref(), &firewall).await?;
    follow_early_builds(&cfg).await;
    platform.register_services(&cfg, &inference).await?;

    // ─── Verifying ──────────────────────────────────────────────────────
    ui::section("Verifying");
    let issues = platform.verify(&cfg, &inference).await?;
    if issues > 0 {
        ui::warn(&format!("{issues} post-install issue(s) — run `virtues doctor` for details"));
    }

    // ─── Handoff ───────────────────────────────────────────────────────
    ui::section("Done");
    if cli.from_app.is_some() {
        let json = platform.pair_for_app(&cfg).await?;
        println!("{}", pair_line(&json));
        ui::ok("Install complete. The Virtues app pairs with this server next.");
        return Ok(());
    }
    ui::ok("Install complete.");
    // The code, the server's addresses and the QR code, as `virtues pair`
    // prints them, then the one thing to do with them. The server is running
    // and stays installed whether or not this prints.
    if let Err(e) = platform.print_pairing(&cfg).await {
        ui::warn(&format!(
            "{e:#}. Run `sudo -u {} {} pair` for a pairing code.",
            cfg.service_user,
            cfg.binary_path().display()
        ));
        return Ok(());
    }
    println!();
    println!("  Open the Virtues app and enter this code, or scan the QR code with it.");
    // A firewall the install left closed stops the app's search and a typed
    // code, so the line about it is the last thing on the screen.
    for advice in ui::kept_advice() {
        ui::warn(&advice);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_with_a_prerelease_part_is_an_early_build() {
        assert!(early_tag("v0.2.0-staging.17"));
        assert!(early_tag("0.2.0-rc.1"));
        assert!(early_tag("edge"));
        assert!(!early_tag("v0.2.0"));
        assert!(!early_tag("v1.10.3"));
    }

    #[test]
    fn the_app_reads_one_pairing_line() {
        let json = r#"{"code":"ABCD-1234","addresses":["http://127.0.0.1:8000"],"expires_at":"2026-01-01T00:00:00Z"}"#;
        assert_eq!(pair_line(json), format!("VIRTUES_PAIR {json}"));
        assert!(!pair_line(json).contains('\n'));
    }
}
