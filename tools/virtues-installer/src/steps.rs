//! Discrete install steps — each is an idempotent operation that runs a
//! handful of shell-outs and reports its outcome.
//!
//! The functions in this module are deliberately tiny; the real logic
//! lives in the underlying CLIs (apt, dnf, systemctl, createdb).
//! We're an orchestration layer + visual identity, not a re-implementation.
//!
//! Every step is idempotent — running the installer twice on a working
//! box must converge, never regress (in particular, never rotate the
//! encryption key, never wipe the lake, never re-issue the box's CA).

use anyhow::{anyhow, Context, Result};
use indicatif::{ProgressBar, ProgressStyle};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

use crate::ui;

/// Detected target environment.
pub struct Target {
    pub arch: &'static str,
    pub pkg_mgr: PkgMgr,
    pub distro: String,
    pub distro_version: String,
    /// The release codename apt repositories are keyed by. A derivative names
    /// the release it is built on (`UBUNTU_CODENAME` on Mint and Pop!_OS,
    /// `DEBIAN_CODENAME` on LMDE), since its own codename has no PGDG packages.
    pub codename: Option<String>,
    /// The PGDG codename to add, when the distro's own archive has no
    /// PostgreSQL 18. Pre-flight sets it (`preflight::postgres_source`).
    pub pgdg: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PkgMgr {
    Apt,
    Dnf,
    /// Arch and the systems built on it (Omarchy, EndeavourOS, CachyOS,
    /// Manjaro).
    Pacman,
}

/// The package manager for an `/etc/os-release` `ID`, or failing that its
/// `ID_LIKE`, which a derivative uses to name the system it is built on.
fn pkg_mgr_for(id: &str, id_like: &str) -> Option<PkgMgr> {
    let like = |name: &str| id_like.split_whitespace().any(|l| l == name);
    match id {
        "debian" | "ubuntu" => Some(PkgMgr::Apt),
        "fedora" | "rhel" | "centos" | "rocky" | "almalinux" => Some(PkgMgr::Dnf),
        "arch" | "archarm" => Some(PkgMgr::Pacman),
        _ if like("debian") || like("ubuntu") => Some(PkgMgr::Apt),
        _ if like("fedora") || like("rhel") => Some(PkgMgr::Dnf),
        _ if like("arch") => Some(PkgMgr::Pacman),
        _ => None,
    }
}

pub fn detect() -> Result<Target> {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        other => return Err(anyhow!("unsupported arch: {other} (need x86_64 or aarch64)")),
    };

    let release = std::fs::read_to_string("/etc/os-release")
        .context("reading /etc/os-release")?;
    let id = field(&release, "ID").unwrap_or_else(|| "unknown".to_string());
    let id_like = field(&release, "ID_LIKE").unwrap_or_default();
    let version = field(&release, "VERSION_ID").unwrap_or_else(|| "0".to_string());

    let pkg_mgr = pkg_mgr_for(&id, &id_like).ok_or_else(|| {
        anyhow!(
            "Virtues installs on Debian, Ubuntu, Fedora and Arch, and the systems built on them. \
             This one calls itself '{id}' in /etc/os-release, so nothing was changed."
        )
    })?;

    Ok(Target {
        arch,
        pkg_mgr,
        distro: id,
        distro_version: version,
        codename: field(&release, "UBUNTU_CODENAME")
            .or_else(|| field(&release, "DEBIAN_CODENAME"))
            .or_else(|| field(&release, "VERSION_CODENAME"))
            .filter(|c| !c.is_empty()),
        pgdg: None,
    })
}

fn field(s: &str, key: &str) -> Option<String> {
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix(&format!("{key}=")) {
            return Some(rest.trim_matches('"').to_string());
        }
    }
    None
}

/// Run a shell-out with an animated spinner, capturing output to the install
/// log on success. On failure, surface the last 30 lines of output so the
/// user has context without scrolling.
pub async fn run_step(label: &str, mut cmd: Command) -> Result<()> {
    let spinner = ProgressBar::new_spinner();
    spinner.set_style(
        ProgressStyle::with_template("  {spinner:.dim} {msg}")
            .unwrap()
            .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]),
    );
    spinner.set_message(label.to_string());
    spinner.enable_steady_tick(Duration::from_millis(100));

    let output = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .with_context(|| format!("spawning {label}"))?;

    spinner.finish_and_clear();
    if output.status.success() {
        ui::ok(label);
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = stderr.lines().rev().take(30).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        eprintln!();
        eprintln!("  ✖ {label} (exit {:?})", output.status.code());
        for line in tail {
            eprintln!("    {line}");
        }
        Err(anyhow!("{label} failed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_derivative_gets_the_package_manager_of_the_system_it_is_built_on() {
        assert_eq!(pkg_mgr_for("ubuntu", "debian"), Some(PkgMgr::Apt));
        assert_eq!(pkg_mgr_for("pop", "ubuntu debian"), Some(PkgMgr::Apt));
        assert_eq!(pkg_mgr_for("fedora", ""), Some(PkgMgr::Dnf));
        assert_eq!(pkg_mgr_for("rocky", "rhel centos fedora"), Some(PkgMgr::Dnf));
        assert_eq!(pkg_mgr_for("arch", ""), Some(PkgMgr::Pacman));
        assert_eq!(pkg_mgr_for("omarchy", "arch"), Some(PkgMgr::Pacman));
        assert_eq!(pkg_mgr_for("endeavouros", "arch"), Some(PkgMgr::Pacman));
        assert_eq!(pkg_mgr_for("cachyos", "arch"), Some(PkgMgr::Pacman));
        // A whole word, so `ID_LIKE=archive` or `ID_LIKE=suse` names nothing.
        assert_eq!(pkg_mgr_for("archive", "archive"), None);
        assert_eq!(pkg_mgr_for("opensuse-leap", "suse opensuse"), None);
        assert_eq!(pkg_mgr_for("alpine", ""), None);
    }
}

// Path constants live on `config::InstallConfig` now so advanced operators
// can override via env vars at install time. The const helpers that used
// to live here were dead code after the InstallConfig migration.
