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
//! Who answers depends on the system. On a Mac, macOS's own responder
//! (mDNSResponder) already owns `<host>.local`, so the server registers the
//! service with it ([`bonjour`]) and publishes no address records itself. A
//! second responder announcing the same host name looks to macOS like
//! another computer using it, and macOS renames the Mac (`<host>-2.local`)
//! every time the server starts. Elsewhere the server runs its own responder
//! (`mdns-sd`), which announces the machine's addresses under that name.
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

#[cfg(not(target_os = "macos"))]
const SERVICE_TYPE: &str = "_http._tcp.local.";

/// The TXT records a browse checks.
const PROPERTIES: [(&str, &str); 2] = [("path", "/"), ("service", "virtues")];

/// The server's registration with its mDNS responder, withdrawn when the
/// server stops so other devices drop it at once rather than after its TTL.
pub(crate) struct Advertisement(Responder);

#[cfg(target_os = "macos")]
type Responder = bonjour::Registration;

#[cfg(not(target_os = "macos"))]
struct Responder {
    daemon: mdns_sd::ServiceDaemon,
    fullname: String,
}

impl Advertisement {
    /// Send the goodbye for the registration. On a Mac, mDNSResponder sends
    /// it when the registration is released. Elsewhere this stops the
    /// server's own responder, waiting up to a second for the goodbye to go
    /// out.
    pub(crate) fn withdraw(self) {
        #[cfg(target_os = "macos")]
        drop(self.0);
        #[cfg(not(target_os = "macos"))]
        {
            let Responder { daemon, fullname } = self.0;
            if let Ok(done) = daemon.unregister(&fullname) {
                let _ = done.recv_timeout(std::time::Duration::from_secs(1));
            }
            let _ = daemon.shutdown();
        }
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
    responder(&host, port).map(Advertisement)
}

#[cfg(target_os = "macos")]
fn responder(host: &str, port: u16) -> Option<Responder> {
    let name = instance_name(host);
    match bonjour::register(&name, "_http._tcp", port, &PROPERTIES) {
        Ok(registration) => {
            tracing::info!("Advertising {name} on port {port} through Bonjour");
            Some(registration)
        }
        Err(e) => {
            tracing::warn!("Couldn't advertise this server through Bonjour, so apps won't find it by name: {e}");
            None
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn responder(host: &str, port: u16) -> Option<Responder> {
    let info = match service_info(host, port) {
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
    Some(Responder { daemon, fullname })
}

/// The registration: every address of this machine, updated as interfaces
/// come and go.
#[cfg(not(target_os = "macos"))]
fn service_info(host: &str, port: u16) -> Result<mdns_sd::ServiceInfo, mdns_sd::Error> {
    Ok(mdns_sd::ServiceInfo::new(SERVICE_TYPE, &instance_name(host), &format!("{host}.local."), "", port, &PROPERTIES[..])?
        .enable_addr_auto())
}

/// The service registered with macOS's own responder, through the DNS-SD
/// API in libSystem (`dns_sd.h`).
#[cfg(target_os = "macos")]
mod bonjour {
    use std::ffi::{c_char, c_void, CString};

    type ServiceRef = *mut c_void;
    type Reply = unsafe extern "C" fn(ServiceRef, u32, i32, *const c_char, *const c_char, *const c_char, *mut c_void);

    extern "C" {
        fn DNSServiceRegister(
            sd_ref: *mut ServiceRef,
            flags: u32,
            interface_index: u32,
            name: *const c_char,
            regtype: *const c_char,
            domain: *const c_char,
            host: *const c_char,
            port: u16,
            txt_len: u16,
            txt_record: *const c_void,
            callback: Option<Reply>,
            context: *mut c_void,
        ) -> i32;
        fn DNSServiceRefDeallocate(sd_ref: ServiceRef);
    }

    /// A live registration. mDNSResponder answers for it until it is
    /// dropped, or until this process exits, however it exits. Nothing
    /// watches mDNSResponder, so if it restarts the service is gone until
    /// the server restarts; apps that scan the subnet still find it.
    pub(super) struct Registration(ServiceRef);

    // The reference is only released, once, from whichever thread drops it.
    unsafe impl Send for Registration {}

    impl Drop for Registration {
        fn drop(&mut self) {
            // SAFETY: the reference came from a successful DNSServiceRegister
            // and is released exactly once, here.
            unsafe { DNSServiceRefDeallocate(self.0) }
        }
    }

    /// Register `name` as `regtype` on `port` with these TXT records, in the
    /// local domain, on every interface, at this Mac's own host name.
    /// Without a callback mDNSResponder renames the instance itself if
    /// another one on the network has the name, so nothing has to read its
    /// replies.
    pub(super) fn register(name: &str, regtype: &str, port: u16, properties: &[(&str, &str)]) -> Result<Registration, String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let regtype = CString::new(regtype).map_err(|e| e.to_string())?;
        let txt = txt_record(properties)?;
        let txt_len = u16::try_from(txt.len()).map_err(|_| "the TXT record is too long".to_string())?;
        let mut sd_ref: ServiceRef = std::ptr::null_mut();
        // SAFETY: every pointer is valid for the call, null where dns_sd.h
        // allows it (domain, host, callback, context), and the port is in
        // network byte order as the API takes it.
        let err = unsafe {
            DNSServiceRegister(
                &mut sd_ref,
                0,
                0,
                name.as_ptr(),
                regtype.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                port.to_be(),
                txt_len,
                txt.as_ptr().cast(),
                None,
                std::ptr::null_mut(),
            )
        };
        if err != 0 || sd_ref.is_null() {
            return Err(format!("DNSServiceRegister returned {err}"));
        }
        Ok(Registration(sd_ref))
    }

    /// A TXT record's wire form: each `key=value` behind its length byte.
    pub(super) fn txt_record(properties: &[(&str, &str)]) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        for (k, v) in properties {
            let entry = format!("{k}={v}");
            let len = u8::try_from(entry.len()).map_err(|_| format!("the TXT entry {k} is longer than 255 bytes"))?;
            out.push(len);
            out.extend_from_slice(entry.as_bytes());
        }
        Ok(out)
    }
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
    #[cfg(not(target_os = "macos"))]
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

    /// What mDNSResponder publishes for the server: `path=/` and
    /// `service=virtues`, each behind its length byte.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_bonjour_txt_record_is_what_the_apps_look_for() {
        let txt = bonjour::txt_record(&PROPERTIES).unwrap();
        assert_eq!(txt, b"\x06path=/\x0fservice=virtues".to_vec());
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
