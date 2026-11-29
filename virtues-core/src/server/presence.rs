//! The server on the machine and the network it runs on: the mDNS
//! advertisement the apps look for, and on a Mac, a sleep assertion while the
//! Mac is on power.
//!
//! Both run only on an install (the env file at `box_env::installed_path`),
//! so a dev checkout neither announces itself on the network nor keeps the
//! developer's Mac awake.
//!
//! ## The advertisement
//!
//! `_http._tcp` on the server's port, named `Virtues on <host name>`, with
//! the TXT records `path=/` and `service=virtues`. A browse keeps only
//! `_http._tcp` answers whose `service` record is `virtues`, and builds the
//! address from the answer's host name and port. The phone and Mac apps' `serversOnNetwork` scans the
//! subnet on port 8000 and reads no mDNS at all. The host name is the one the
//! system already answers for on the network (`<host>.local`), so the address
//! the desktop app builds is the one `virtues pair` prints.
//!
//! A Linux box installed before the server advertised itself has Avahi
//! publishing the same service from [`AVAHI_SERVICE`]. Two responders with one
//! instance name give a browser two answers for one server, so the server
//! leaves the advertisement to Avahi while that file exists. The installer
//! leaves Avahi and the file in place on those boxes, and uninstall removes
//! the file.

use std::path::Path;

/// The service file installers before the server's own advertisement wrote
/// for Avahi.
const AVAHI_SERVICE: &str = "/etc/avahi/services/virtues.service";

const SERVICE_TYPE: &str = "_http._tcp.local.";

/// The server's registration with its mDNS responder, withdrawn when the
/// server stops so other devices drop it at once rather than after its TTL.
pub(crate) struct Advertisement {
    daemon: mdns_sd::ServiceDaemon,
    fullname: String,
}

impl Advertisement {
    /// Send the goodbye for the registration and stop the responder. Waits
    /// up to a second for the goodbye to go out.
    pub(crate) fn withdraw(self) {
        if let Ok(done) = self.daemon.unregister(&self.fullname) {
            let _ = done.recv_timeout(std::time::Duration::from_secs(1));
        }
        let _ = self.daemon.shutdown();
    }
}

/// Advertise the server on `port`, or `None` when this machine shouldn't or
/// can't. A failure is logged and the server runs on: devices that pair by
/// address or through the relay never needed the advertisement.
pub(crate) fn advertise(port: u16) -> Option<Advertisement> {
    if !crate::box_env::installed_path().exists() {
        return None;
    }
    if cfg!(target_os = "linux") && Path::new(AVAHI_SERVICE).exists() {
        tracing::info!("Avahi advertises this server ({AVAHI_SERVICE}), so the server doesn't advertise itself");
        return None;
    }
    let host = host_name();
    let info = match service_info(&host, port) {
        Ok(info) => info,
        Err(e) => {
            tracing::warn!("Couldn't describe the mDNS advertisement for {host}: {e}");
            return None;
        }
    };
    let fullname = info.get_fullname().to_string();
    let daemon = match mdns_sd::ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!("Couldn't start the mDNS responder, so apps won't find this server by name: {e}");
            return None;
        }
    };
    if let Err(e) = daemon.register(info) {
        tracing::warn!("Couldn't advertise this server on the network: {e}");
        let _ = daemon.shutdown();
        return None;
    }
    tracing::info!("Advertising {fullname} on port {port}");
    Some(Advertisement { daemon, fullname })
}

/// The registration: every address of this machine, updated as interfaces
/// come and go.
fn service_info(host: &str, port: u16) -> Result<mdns_sd::ServiceInfo, mdns_sd::Error> {
    let properties = [("path", "/"), ("service", "virtues")];
    Ok(mdns_sd::ServiceInfo::new(SERVICE_TYPE, &instance_name(host), &format!("{host}.local."), "", port, &properties[..])?
        .enable_addr_auto())
}

/// The instance name Avahi's file gave the service (`Virtues on %h`).
fn instance_name(host: &str) -> String {
    format!("Virtues on {host}")
}

/// The name this machine answers for on the network, without `.local`. On a
/// Mac that is its Bonjour name (`scutil --get LocalHostName`), which can
/// differ from `hostname`. Elsewhere it is the first label of the host name.
fn host_name() -> String {
    let read = |program: &str, args: &[&str]| {
        std::process::Command::new(program)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let bonjour = if cfg!(target_os = "macos") { read("/usr/sbin/scutil", &["--get", "LocalHostName"]) } else { None };
    let host = bonjour
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .or_else(|| read("hostname", &[]))
        .unwrap_or_else(|| "virtues".to_string());
    first_label(&host)
}

fn first_label(host: &str) -> String {
    host.split('.').next().filter(|l| !l.is_empty()).unwrap_or("virtues").to_string()
}

/// On a Mac, keep it from sleeping while it is on power, for as long as this
/// server runs. `caffeinate -s` holds a "prevent system sleep" assertion that
/// macOS honors only on AC power, so a laptop on battery sleeps as usual, and
/// `-w <pid>` ends the assertion when this process exits, however it exits.
/// Nothing in the Mac's own energy settings changes.
///
/// A laptop with its lid closed still sleeps, assertion or not, unless it is
/// in clamshell mode (on power with an external display connected). That is
/// macOS's rule, and nothing a program can hold changes it.
#[cfg(target_os = "macos")]
pub(crate) fn keep_awake_on_power() {
    if !crate::box_env::installed_path().exists() {
        return;
    }
    let pid = std::process::id().to_string();
    let spawned = tokio::process::Command::new("/usr/bin/caffeinate")
        .args(["-s", "-w", &pid])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match spawned {
        Ok(mut child) => {
            tracing::info!("Keeping this Mac awake while it is on power (caffeinate -s)");
            // Reaps it. It exits on its own only once this process has.
            tokio::spawn(async move {
                if let Ok(status) = child.wait().await {
                    tracing::warn!("caffeinate exited ({status}), so this Mac may sleep on power");
                }
            });
        }
        Err(e) => tracing::warn!("Couldn't start caffeinate, so this Mac may sleep on power: {e}"),
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn keep_awake_on_power() {}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a browse for the server keeps:
    /// `_http._tcp`, a `service=virtues` TXT record, and a host name it can
    /// turn into `http://<host>:<port>`.
    #[test]
    fn the_advertisement_is_what_the_apps_look_for() {
        let info = service_info("virtues", 8000).unwrap();
        assert_eq!(info.get_type(), "_http._tcp.local.");
        assert_eq!(info.get_fullname(), "Virtues on virtues._http._tcp.local.");
        assert_eq!(info.get_hostname(), "virtues.local.");
        assert_eq!(info.get_port(), 8000);
        assert_eq!(info.get_property_val_str("service"), Some("virtues"));
        assert_eq!(info.get_property_val_str("path"), Some("/"));
        assert!(info.is_addr_auto(), "addresses follow the machine's interfaces");
    }

    #[test]
    fn the_host_name_is_its_first_label() {
        assert_eq!(first_label("virtues"), "virtues");
        assert_eq!(first_label("Nicks-Mac-mini.local"), "Nicks-Mac-mini");
        assert_eq!(first_label("box.example.com"), "box");
        assert_eq!(first_label(""), "virtues");
        assert_eq!(instance_name("Nicks-Mac-mini"), "Virtues on Nicks-Mac-mini");
    }
}
