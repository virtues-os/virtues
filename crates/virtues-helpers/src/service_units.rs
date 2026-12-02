//! How the server's services are named, and where their definitions live,
//! under systemd on Linux and launchd on a Mac. Callers name a service by its
//! Linux unit name (`virtues`, `virtues-embed`, `postgresql`), and [`name`]
//! gives this machine's name for it.
//!
//! Starting, stopping and the root verbs are virtues-core's `service`, which
//! builds on these.

use std::path::{Path, PathBuf};

use crate::install_manifest::Platform;

/// Which service manager runs the server's services.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Systemd,
    Launchd,
}

/// This machine's service manager, from the install manifest.
pub fn manager() -> Manager {
    manager_for(crate::install_manifest::platform())
}

pub fn manager_for(platform: Platform) -> Manager {
    match platform {
        Platform::Linux => Manager::Systemd,
        Platform::Macos => Manager::Launchd,
    }
}

/// Where launchd loads system daemons from.
const LAUNCH_DAEMONS: &str = "/Library/LaunchDaemons";
/// Where the installer writes systemd units.
const SYSTEMD_UNITS: &str = "/etc/systemd/system";
/// The prefix of every Virtues LaunchDaemon label.
pub const LABEL_PREFIX: &str = "com.virtues.";
/// `unit` as this machine names it. See the module doc.
pub fn name(unit: &str) -> String {
    name_for(manager(), unit)
}

pub fn name_for(manager: Manager, unit: &str) -> String {
    let unit = unit.strip_suffix(".service").unwrap_or(unit);
    match manager {
        Manager::Systemd => unit.to_string(),
        Manager::Launchd => {
            if unit.starts_with(LABEL_PREFIX) {
                unit.to_string()
            } else if unit == "virtues" {
                format!("{LABEL_PREFIX}server")
            } else if unit == "postgresql" {
                format!("{LABEL_PREFIX}postgres")
            } else {
                format!("{LABEL_PREFIX}{}", unit.strip_prefix("virtues-").unwrap_or(unit))
            }
        }
    }
}

/// The file that defines `unit`: its systemd unit file or its plist.
pub fn definition(unit: &str) -> PathBuf {
    definition_for(manager(), unit)
}

pub fn definition_for(manager: Manager, unit: &str) -> PathBuf {
    let name = name_for(manager, unit);
    match manager {
        Manager::Systemd => Path::new(SYSTEMD_UNITS).join(format!("{name}.service")),
        Manager::Launchd => Path::new(LAUNCH_DAEMONS).join(format!("{name}.plist")),
    }
}

/// Whether the installer (or a model change) put `unit` on this machine.
pub fn is_installed(unit: &str) -> bool {
    definition(unit).exists()
}
