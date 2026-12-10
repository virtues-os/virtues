//! `sudo virtues uninstall` — remove a box install from this machine.
//!
//! Design rules (from the onboarding-rewrite doctrine):
//!
//! 1. **The manifest is COMPUTED, not hardcoded-then-deleted.** We probe each
//!    artifact the installer can create, print exactly what was found, and
//!    delete exactly that list. An uninstall that guesses is how you delete
//!    the wrong thing on a customized install.
//!
//!    That rule was true of the *probe* and false of the list it probed
//!    from — a `const UNITS` here that still named `virtues-wireguard`
//!    (deleted with the move to the relay, and actively retired by
//!    `cli::update`) and had never heard of the display, first-boot or
//!    captive-redirect units an appliance install writes. So uninstalling an
//!    appliance left a kiosk enabled against a server that no longer existed,
//!    a polkit grant for a deleted user, and a wildcard-DNS drop-in. The list
//!    now comes from `install.json`, written by the thing that created the
//!    artifacts; see `crate::install_manifest`.
//! 2. **Two confirmation factors:** root via sudo (the password) + typing the
//!    box's hostname (proves you know WHICH machine you're wiping — the
//!    GitHub-delete-repo pattern). `--force` skips the typed phrase for
//!    scripted dev/CI loops; root is still required.
//! 3. **Two tiers:** default = full purge. `--keep-data` removes the moving
//!    parts (binaries, units, avahi, WG iface) but keeps `/var/lib/virtues`
//!    (env + ENCRYPTION KEY + lake) and the Postgres db/role + system user,
//!    so a later reinstall picks the box back up where it left off. This is
//!    the dev-loop tier.
//! 4. **Shared infra is left alone.** Postgres the *server*, avahi, and
//!    WireGuard packages all stay — we only remove what is ours. The
//!    llama-server sidecars (units + binary) ARE ours (the installer put
//!    them there; nothing else uses them), so they go. The GGUFs live
//!    under the data dir and follow its tier (`--purge-models` removes
//!    them even with `--keep-data`; they re-download on reinstall).
//!
//! Everything is best-effort with per-item reporting: a missing artifact is a
//! skip, not an error, so the command is idempotent and safe to re-run.
//!
//! A Mac install has its own layout and its own list (`mac` below), under the
//! same rules and confirmation.

use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::ui;
use crate::install_manifest::Platform;

/// Units to look for when `install.json` is absent or says nothing — a box
/// installed before the manifest carried a unit list.
///
/// Every unit the installer has ever written, so an old box is still cleaned
/// up completely. `virtues-wireguard` stays in THIS list and only this one: it
/// is exactly the legacy artifact a pre-relay box still has, and the fallback
/// is where legacy belongs. It must not come back to the declared list.
const LEGACY_UNITS: &[&str] = &[
    "virtues-display.service",
    "virtues.service",
    "virtues-embed.service",
    "virtues-embed-next.service",
    "virtues-rerank.service",
    "virtues-qnnd.service",
    "virtues-captive-redirect.service",
    "virtues-firstboot.service",
    "virtues-wireguard.service",
    // The job the `data-disk-layout` repair starts, and the unit that runs
    // it again at boot while a move is unfinished.
    "virtues-data-disk.service",
    "virtues-data-disk-boot.service",
];

/// Files outside `/etc/systemd/system` that exist only because we put them
/// there. Same fallback role as [`LEGACY_UNITS`].
const LEGACY_EXTRA_FILES: &[&str] = &[
    "/usr/local/lib/virtues/display.py",
    "/usr/local/sbin/virtues-firstboot.sh",
    "/etc/polkit-1/rules.d/50-virtues-network.rules",
    "/etc/NetworkManager/dnsmasq-shared.d/00-virtues-captive.conf",
    // Must go, and must go BEFORE the data dir does: it makes Postgres refuse
    // to start without a mount that a full uninstall is about to remove.
    // Leaving it behind bricks the distro's Postgres on a machine we no longer
    // occupy — the single rudest thing an uninstall could do to a shared box.
    "/etc/systemd/system/postgresql@.service.d/10-virtues-data-mount.conf",
    // Give the power key back to logind. Leaving this behind means the button
    // on a machine we no longer occupy does nothing at all — neither our reset
    // nor the power-off the hardware label implies.
    "/etc/systemd/logind.conf.d/10-virtues-power-key.conf",
    // The script that job runs.
    "/usr/local/lib/virtues/move-releases-to-data-disk.sh",
];

/// The systemd drop-in older releases wrote to arm a board's hardware watchdog.
const WATCHDOG_DROPIN: &str = "/etc/systemd/system.conf.d/10-virtues-watchdog.conf";

const BINARIES: &[&str] = &[
    "/usr/local/bin/virtues",
    "/usr/local/bin/virtues-wireguard",
    "/usr/local/bin/llama-server",
    "/usr/local/bin/virtues-qnnd",
];
const WEB_DIR: &str = "/usr/local/share/virtues";
/// The mount units `tools/move-releases-to-data-disk.sh` writes on a
/// hardware server. One bind-mounts the releases at [`WEB_DIR`], the other
/// [`STATE_ON_DISK`] at the state root.
const RELEASES_MOUNT_UNIT: &str = "usr-local-share-virtues.mount";
const STATE_MOUNT_UNIT: &str = "var-lib-virtues.mount";
const STATE_ON_DISK: &str = "/srv/virtues/state";
const AVAHI_SERVICE: &str = "/etc/avahi/services/virtues.service";
/// The state root the installer configured (`paths::installed_data_dir`).
/// Not `paths::data_dir`: an override in root's environment must not change
/// what this deletes.
fn data_dir() -> PathBuf {
    crate::paths::installed_data_dir()
}
/// Relocated on an appliance (a symlink into the data dir); a real,
/// distro-owned directory everywhere else.
const PG_LINK: &str = "/var/lib/postgresql";
fn models_dir() -> PathBuf {
    data_dir().join("models")
}
/// Where `tools/move-releases-to-data-disk.sh` has put the releases: in the
/// state root (its first versions) or beside it on the data disk. They are
/// program files, not data, so they go even with `--keep-data`.
fn releases_copies() -> [PathBuf; 2] {
    [data_dir().join("install"), PathBuf::from("/srv/virtues/releases")]
}

/// The `What=` of one of our mount units, if it is installed.
fn mount_unit_source(unit: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(format!("/etc/systemd/system/{unit}")).ok()?;
    text.lines().find_map(|l| l.strip_prefix("What=")).map(PathBuf::from)
}

// ── What uninstall may delete ───────────────────────────────────────────
//
// Uninstall runs as root and takes its list from the install manifest. The
// manifest is read only when root owns it (`install_manifest::load_trusted`),
// and on top of that each path it names must be one Virtues installs, so a
// damaged or hand-edited manifest cannot aim a delete anywhere else. A path
// that fails is left and said so.

/// The state roots Virtues installs: one per system.
fn expected_state_root(path: &Path, platform: Platform) -> bool {
    path == Path::new(match platform {
        Platform::Linux => crate::paths::DEFAULT_DATA_DIR,
        Platform::Macos => "/usr/local/var/virtues",
    })
}

/// The bundled Postgres's folder (`database::cluster`): one per system.
fn expected_postgres_root(path: &Path, platform: Platform) -> bool {
    path == Path::new(match platform {
        Platform::Linux => "/var/lib/virtues-postgres",
        Platform::Macos => "/usr/local/var/virtues-postgres",
    })
}

/// A plain name of ours, made only of lowercase letters, digits, `-` and `.`,
/// so it cannot climb out of the folder it is joined onto.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains("..") && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.'))
}

/// A systemd unit Virtues writes: `virtues*.service`.
fn expected_unit(unit: &str) -> bool {
    unit.starts_with("virtues") && unit.ends_with(".service") && plain_name(unit)
}

/// A LaunchDaemon label Virtues loads: `com.virtues.<name>`.
fn expected_label(label: &str) -> bool {
    label.strip_prefix("com.virtues.").is_some_and(|rest| plain_name(rest) && !rest.contains('.'))
}

/// A file outside the unit folder that the installer lists: one it has ever
/// written on Linux, a unit of ours, or one of our plists on a Mac.
fn expected_extra_file(path: &str, platform: Platform) -> bool {
    match platform {
        Platform::Linux => {
            LEGACY_EXTRA_FILES.contains(&path)
                || path.strip_prefix("/etc/systemd/system/").is_some_and(expected_unit)
        }
        Platform::Macos => path
            .strip_prefix("/Library/LaunchDaemons/")
            .and_then(|f| f.strip_suffix(".plist"))
            .is_some_and(expected_label),
    }
}

/// A program an update or the installer let through the macOS firewall:
/// the server in one of the release slots.
fn expected_firewall_program(program: &str) -> bool {
    program
        .strip_prefix("/usr/local/share/virtues/releases/")
        .and_then(|rest| rest.strip_suffix("/virtues"))
        .is_some_and(|slot| !slot.is_empty() && !slot.contains('/') && !slot.contains(".."))
}

/// Say that `what` was left because it is not where Virtues installs.
fn refuse(what: &Path) {
    ui::warn(&format!(
        "left {}: it is not a path Virtues installs, so uninstall won't delete it. Remove it yourself if it is yours to remove.",
        what.display()
    ));
}

struct Manifest {
    units: Vec<String>,
    binaries: Vec<&'static str>,
    /// Kiosk shim, first-boot script, polkit rule, dnsmasq drop-in.
    extra_files: Vec<String>,
    /// `/var/lib/postgresql` is OUR symlink into the data dir, not the
    /// distro's directory.
    pg_symlink: bool,
    /// [`RELEASES_MOUNT_UNIT`] is installed.
    releases_mount: bool,
    /// The releases the move script put on the data disk, if any.
    releases_copy: Option<PathBuf>,
    /// [`STATE_MOUNT_UNIT`] is installed and mounts [`STATE_ON_DISK`].
    state_mount: bool,
    web_dir: bool,
    avahi: bool,
    data_dir: bool,
    pg: bool,
    /// The folder holding the bundled Postgres's cluster and socket
    /// (`database::cluster`'s `root`), which is ours. The distro's never is.
    pg_cluster: Option<PathBuf>,
    /// The bundled Postgres's OS account, when it exists.
    pg_user: Option<String>,
    system_user: bool,
    models_dir: bool,
}

pub async fn run(keep_data: bool, purge_models: bool, force: bool) -> Result<()> {
    // Root gate — we touch /usr/local, /etc/systemd, postgres, userdel.
    if !is_root() {
        return Err(anyhow!("uninstall must run as root: sudo virtues uninstall"));
    }
    if crate::install_manifest::platform() == crate::install_manifest::Platform::Macos {
        return mac::run(keep_data, purge_models, force);
    }

    let m = probe(purge_models);
    if m.is_empty() {
        ui::skip("nothing to remove — no Virtues install artifacts found");
        return Ok(());
    }

    print_manifest(&m, keep_data);

    if !confirmed(force, keep_data) {
        return Ok(());
    }

    println!();

    // ── Stop & remove systemd units ─────────────────────────────────────
    for unit in &m.units {
        crate::service::stop(unit);
        crate::service::disable(unit);
        let path = format!("/etc/systemd/system/{unit}");
        report(std::fs::remove_file(&path).is_ok(), &format!("removed {path}"));
    }
    if !m.units.is_empty() {
        crate::service::reload_definitions();
    }

    // ── The releases mount ──────────────────────────────────────────────
    // After the services, which run from it. Before the release folder is
    // removed: through a live mount, that removal would empty the copy and
    // then fail on the mount point.
    if m.releases_mount {
        unmount_releases();
    }

    // ── Files the units point at ────────────────────────────────────────
    // After the units, never before: removing a file out from under a running
    // unit (an old box's `virtues-display` kiosk) would leave it restarting into a missing
    // script every 5s for as long as the rest of this takes.
    for f in &m.extra_files {
        report(std::fs::remove_file(f).is_ok(), &format!("removed {f}"));
    }
    // Not in `extra_files`: older releases armed a board's hardware watchdog
    // from an update's repair pass, which doesn't rewrite the manifest.
    // Removing it hands the watchdog back to the OS default (off) at the
    // reload below.
    let watchdog = WATCHDOG_DROPIN;
    let had_watchdog = std::path::Path::new(watchdog).exists();
    if had_watchdog {
        report(std::fs::remove_file(watchdog).is_ok(), &format!("removed {watchdog}"));
    }
    // NetworkManager and polkit both re-read their drop-in directories on
    // their own schedule; nudge them so the grant is gone now rather than at
    // the next reload.
    if m.extra_files.iter().any(|f| f.contains("NetworkManager")) {
        run_quiet("sh", &["-c", "systemctl reload NetworkManager 2>/dev/null || true"]);
    }
    // A systemd drop-in is only gone once systemd has been told. Without this,
    // the Postgres mount guard stays live in the loaded unit for the rest of
    // this boot — and the data dir it requires is about to be deleted, which
    // would leave the machine's Postgres refusing to start until someone
    // reloaded by hand.
    if had_watchdog || m.extra_files.iter().any(|f| f.starts_with("/etc/systemd/")) {
        crate::service::reload_definitions();
    }

    // ── Binaries + web UI + mDNS advertisement ──────────────────────────
    for bin in &m.binaries {
        report(std::fs::remove_file(bin).is_ok(), &format!("removed {bin}"));
    }
    if m.web_dir && is_mount_point(Path::new(WEB_DIR)) {
        ui::skip(&format!("skipped: {WEB_DIR} is still mounted, so it was left"));
    } else if m.web_dir {
        // A link (from the move script's first version) is removed, never
        // followed: `remove_dir_all` does not follow a symlink.
        report(
            std::fs::remove_dir_all(WEB_DIR).is_ok(),
            &format!("removed {WEB_DIR}"),
        );
    }
    if let Some(copy) = m.releases_copy.as_ref().filter(|_| !is_mount_point(Path::new(WEB_DIR))) {
        report(remove_real_dir(copy), &format!("removed {} (the releases on the data disk)", copy.display()));
    }
    if m.avahi {
        report(
            std::fs::remove_file(AVAHI_SERVICE).is_ok(),
            &format!("removed {AVAHI_SERVICE}"),
        );
        run_quiet("sh", &["-c", "systemctl reload avahi-daemon 2>/dev/null || true"]);
    }

    // ── Firewall ports and the console socket's folder ─────────────────
    close_firewall();
    let tmpfiles = crate::cli::system_repairs::CONSOLE_TMPFILES;
    if std::path::Path::new(tmpfiles).exists() {
        report(std::fs::remove_file(tmpfiles).is_ok(), &format!("removed {tmpfiles}"));
    }
    if std::path::Path::new("/run/virtues").is_dir() {
        report(std::fs::remove_dir_all("/run/virtues").is_ok(), "removed /run/virtues");
    }

    // ── GGUF models (opt-in with --keep-data; full purge removes the whole
    //    data dir below anyway). They re-download on the next install. ────
    if m.models_dir {
        report(
            std::fs::remove_dir_all(models_dir()).is_ok(),
            &format!("removed {} (GGUFs re-download on reinstall)", models_dir().display()),
        );
    }

    // ── Undo the Postgres relocation ────────────────────────────────────
    // Hardware Virtues shipped symlinked /var/lib/postgresql into the data
    // dir. A full purge undoes it: the data dir is about to be deleted, and
    // a symlink into nothing would leave the machine's Postgres unable to
    // start for anything else that ever wanted it ("shared infra is left
    // alone" is one of this command's rules).
    //
    // --keep-data leaves the link: the kept cluster lives behind it, and
    // nothing recreates it any more (the installer no longer moves Postgres),
    // so removing it would leave a reinstall with an empty database beside
    // the kept one.
    //
    // Only ever removes a SYMLINK. A DIY box's /var/lib/postgresql is a real
    // directory holding somebody's databases and is not ours to touch.
    if m.pg_symlink && keep_data {
        ui::skip(&format!("kept the {PG_LINK} link to the kept data dir"));
    } else if m.pg_symlink {
        report(
            std::fs::remove_file(PG_LINK).is_ok(),
            &format!("removed the {PG_LINK} symlink (Postgres back on its own path)"),
        );
        // Give the distro's Postgres somewhere to live again, so a later
        // `pg_createcluster` or apt reinstall behaves normally.
        let _ = std::fs::create_dir_all(PG_LINK);
        run_quiet("sh", &["-c", "chown postgres:postgres /var/lib/postgresql 2>/dev/null || true"]);
    }

    // ── Data tier (skipped with --keep-data) ────────────────────────────
    if keep_data {
        ui::skip(&format!("kept {} (env, encryption key, lake)", data_dir().display()));
        if m.state_mount {
            ui::skip(&format!("kept {STATE_MOUNT_UNIT}, which mounts {STATE_ON_DISK} there"));
        }
        ui::skip("kept the Postgres database and the system users");
    } else {
        if m.pg {
            let cluster = crate::database::cluster::get();
            report(
                succeeds(cluster.as_superuser("dropdb").args(["--if-exists", "virtues"])),
                "dropped Postgres database 'virtues'",
            );
            report(
                succeeds(cluster.as_superuser("dropuser").args(["--if-exists", "virtues"])),
                "dropped Postgres role 'virtues'",
            );
        }
        // The bundled Postgres is stopped with the units above, so its whole
        // cluster goes, then its account.
        if let Some(dir) = &m.pg_cluster {
            report(remove_real_dir(dir), &format!("removed {} (the Postgres cluster)", dir.display()));
        }
        if let Some(user) = &m.pg_user {
            report(run_quiet("userdel", &[user]), &format!("removed system user '{user}'"));
            // `userdel` removes a same-named group only where USERGROUPS_ENAB
            // says so.
            if run_quiet("getent", &["group", user]) {
                report(run_quiet("groupdel", &[user]), &format!("removed group '{user}'"));
            }
        }
        // The state root is a bind mount of the data disk's `state` folder:
        // unmount it, then remove the folder itself. The data disk stays
        // mounted at /srv/virtues, as the disk stayed at the state root before.
        if m.state_mount {
            unmount_unit(STATE_MOUNT_UNIT, &data_dir());
            report(
                remove_real_dir(Path::new(STATE_ON_DISK)),
                &format!("removed {STATE_ON_DISK} (env, encryption key, lake)"),
            );
        }
        if m.data_dir {
            report(
                std::fs::remove_dir_all(data_dir()).is_ok(),
                &format!("removed {} (env, encryption key, lake)", data_dir().display()),
            );
        }
        if m.system_user {
            let user = crate::install_manifest::service_user();
            report(run_quiet("userdel", &[user]), &format!("removed system user '{user}'"));
        }
        let group = crate::paths::CONSOLE_GROUP;
        if run_quiet("getent", &["group", group]) {
            report(run_quiet("groupdel", &[group]), &format!("removed group '{group}'"));
        }
    }

    print_done(keep_data);
    Ok(())
}

fn print_done(keep_data: bool) {
    println!();
    if keep_data {
        ui::ok("Virtues removed (data kept). Reinstall any time:");
    } else {
        ui::ok("Virtues fully removed. Reinstall any time:");
    }
    println!(
        "       {}",
        console::style("curl -fsSL https://virtues.com/sh | sudo sh").cyan()
    );
    println!();
}

/// Every unit that might belong to us, declared list ∪ legacy list.
///
/// The union, not a choice between them: the manifest describes the install as
/// it is configured NOW, and a box that was once an appliance and is no longer
/// one — or that predates the unit list — still has the older artifacts on
/// disk. Taking both and then filtering on existence removes everything that
/// is actually there and nothing that isn't.
fn candidate_units() -> Vec<String> {
    let mut out: Vec<String> = LEGACY_UNITS.iter().map(|u| u.to_string()).collect();
    // The bundled Postgres's unit, which the manifest's `postgres` object
    // names. Stopped after the server's, which comes first in the list.
    let cluster = crate::database::cluster::get();
    if cluster.bundled {
        out.push(format!("{}.service", cluster.unit.trim_end_matches(".service")));
    }
    if let Some(m) = crate::install_manifest::get().as_ref() {
        for u in &m.units {
            // The manifest stores bare names; units are addressed with the
            // suffix. Tolerate both so a manifest written either way works.
            let name = if u.ends_with(".service") {
                u.clone()
            } else {
                format!("{u}.service")
            };
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// Same union, for the files that live outside the unit directory.
fn candidate_extra_files() -> Vec<String> {
    let mut out: Vec<String> = LEGACY_EXTRA_FILES.iter().map(|f| f.to_string()).collect();
    if let Some(m) = crate::install_manifest::get().as_ref() {
        for f in &m.extra_files {
            if !out.contains(f) {
                out.push(f.clone());
            }
        }
    }
    out
}

/// Probe every artifact; only existing ones enter the manifest.
fn probe(purge_models: bool) -> Manifest {
    let cluster = crate::database::cluster::get();
    Manifest {
        units: candidate_units()
            .into_iter()
            .filter(|u| expected_unit(u) && Path::new(&format!("/etc/systemd/system/{u}")).exists())
            .collect(),
        binaries: BINARIES
            .iter()
            .copied()
            .filter(|b| Path::new(b).exists())
            .collect(),
        extra_files: candidate_extra_files()
            .into_iter()
            .filter(|f| expected_extra_file(f, Platform::Linux) && Path::new(f).exists())
            .collect(),
        releases_mount: Path::new(&format!("/etc/systemd/system/{RELEASES_MOUNT_UNIT}")).exists(),
        releases_copy: Some(()).filter(|()| expected_state_root(&data_dir(), Platform::Linux)).and_then(|()| {
            let source = mount_unit_source(RELEASES_MOUNT_UNIT);
            let link = std::fs::read_link(WEB_DIR).ok();
            releases_copies()
                .into_iter()
                .find(|c| releases_copy_is_ours(c, source.as_deref(), link.as_deref()))
        }),
        state_mount: expected_state_root(&data_dir(), Platform::Linux)
            && mount_unit_source(STATE_MOUNT_UNIT).as_deref() == Some(Path::new(STATE_ON_DISK)),
        // `symlink_metadata`: the first version of the move script left a
        // link here, and `exists()` would say false once its target is gone.
        web_dir: std::fs::symlink_metadata(WEB_DIR).is_ok(),
        avahi: Path::new(AVAHI_SERVICE).exists(),
        // `symlink_metadata`, not `is_symlink()` on the resolved path: on a box
        // whose data disk is missing the target does not exist, and that is
        // precisely a box someone is likely to be uninstalling.
        pg_symlink: std::fs::symlink_metadata(PG_LINK)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false),
        data_dir: data_dir().exists() && {
            let expected = expected_state_root(&data_dir(), Platform::Linux);
            if !expected {
                refuse(&data_dir());
            }
            expected
        },
        // Postgres db/role on the distro's cluster: probe via its superuser;
        // any failure (postgres not installed, etc.) just means "nothing to
        // drop". A bundled cluster goes whole instead (`pg_cluster`).
        pg: !cluster.bundled
            && cluster
                .as_superuser("psql")
                .args(["-tAc", "SELECT 1 FROM pg_database WHERE datname='virtues'"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
                .unwrap_or(false),
        pg_cluster: cluster.root.clone().filter(|d| cluster.bundled && d.exists()).filter(|d| {
            let expected = expected_postgres_root(d, Platform::Linux);
            if !expected {
                refuse(d);
            }
            expected
        }),
        pg_user: Some(cluster.os_user.clone())
            .filter(|u| cluster.bundled && u == "virtues-postgres" && run_quiet("id", &[u])),
        // Only the account the Linux installer makes, whatever the manifest says.
        system_user: crate::install_manifest::service_user() == crate::install_manifest::DEFAULT_SERVICE_USER
            && Command::new("id")
            .arg(crate::install_manifest::service_user())
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false),
        models_dir: purge_models && models_dir().exists() && expected_state_root(&data_dir(), Platform::Linux),
    }
}

impl Manifest {
    fn is_empty(&self) -> bool {
        self.units.is_empty()
            && self.binaries.is_empty()
            && self.extra_files.is_empty()
            && !self.pg_symlink
            && !self.releases_mount
            && self.releases_copy.is_none()
            && !self.state_mount
            && !self.web_dir
            && !self.avahi
            && !self.data_dir
            && !self.pg
            && self.pg_cluster.is_none()
            && self.pg_user.is_none()
            && !self.system_user
            && !self.models_dir
    }
}

/// Ledger column for the manifest ("mDNS advertisement" is the longest key).
const MANIFEST_COL: usize = 20;

fn print_manifest(m: &Manifest, keep_data: bool) {
    ui::section("Uninstall");
    println!();
    println!("    The following will be removed from this machine:");
    println!();
    for u in &m.units {
        ui::kv_at(MANIFEST_COL, "systemd unit", &format!("/etc/systemd/system/{u}  (stopped + disabled)"));
    }
    for b in &m.binaries {
        ui::kv_at(MANIFEST_COL, "binary", b);
    }
    if m.web_dir {
        ui::kv_at(MANIFEST_COL, "web UI", WEB_DIR);
    }
    if m.releases_mount {
        ui::kv_at(MANIFEST_COL, "systemd unit", &format!("/etc/systemd/system/{RELEASES_MOUNT_UNIT}  (unmounted + disabled)"));
    }
    if let Some(copy) = &m.releases_copy {
        ui::kv_at(MANIFEST_COL, "releases", &format!("{}  (program files, removed even with --keep-data)", copy.display()));
    }
    if m.state_mount && !keep_data {
        ui::kv_at(MANIFEST_COL, "systemd unit", &format!("/etc/systemd/system/{STATE_MOUNT_UNIT}  (mounts {STATE_ON_DISK}, removed with it)"));
    }
    let opened = crate::install_manifest::get().as_ref().map(|m| m.firewall.clone()).unwrap_or_default();
    if !opened.is_empty() {
        ui::kv_at(MANIFEST_COL, "firewall", &format!("{}  (the rules the installer opened)", opened.join(", ")));
    }
    if m.avahi {
        ui::kv_at(MANIFEST_COL, "mDNS advertisement", AVAHI_SERVICE);
    }
    for f in &m.extra_files {
        ui::kv_at(MANIFEST_COL, "installed file", f);
    }
    if m.pg_symlink && !keep_data {
        ui::kv_at(MANIFEST_COL, "Postgres path", &format!("{PG_LINK} symlink  (cluster moves back to its own path)"));
    }
    if m.models_dir {
        ui::kv_at(MANIFEST_COL, "GGUF models", &format!("{}  (re-download on reinstall)", models_dir().display()));
    }
    if keep_data {
        if m.data_dir || m.pg || m.pg_cluster.is_some() || m.system_user {
            println!();
            ui::skip(&format!(
                "kept (--keep-data): {}, the Postgres database, system users",
                data_dir().display()
            ));
        }
    } else {
        if m.pg {
            ui::kv_at(MANIFEST_COL, "Postgres", "database + role 'virtues'  (server stays)");
        }
        if let Some(dir) = &m.pg_cluster {
            ui::kv_at(MANIFEST_COL, "Postgres", &format!("{}  (the whole cluster)", dir.display()));
        }
        if let Some(user) = &m.pg_user {
            ui::kv_at(MANIFEST_COL, "system user", user);
        }
        if m.data_dir {
            ui::kv_at(
                MANIFEST_COL,
                "data",
                &format!("{}  (env, ENCRYPTION KEY, lake)", data_dir().display()),
            );
        }
        if m.system_user {
            ui::kv_at(MANIFEST_COL, "system user", crate::install_manifest::service_user());
        }
    }
}

fn is_root() -> bool {
    crate::service::running_as_root()
}

/// Ask for the hostname unless `force`. `false` when the person typed
/// something else, and nothing may be removed.
fn confirmed(force: bool, keep_data: bool) -> bool {
    if force {
        return true;
    }
    let host = hostname();
    println!();
    println!("  This cannot be undone.{}", if keep_data {
        "  (data is kept: re-install to recover the box)"
    } else {
        "  ALL box data — including the encryption key — will be destroyed."
    });
    if !keep_data {
        println!("  Consider `virtues backup` first.");
    }
    let typed: String = dialoguer::Input::new()
        .with_prompt(format!("Type this box's hostname ('{host}') to confirm"))
        .allow_empty(true)
        .interact_text()
        .unwrap_or_default();
    if typed.trim() != host {
        println!("Hostname mismatch — aborting. Nothing was removed.");
        return false;
    }
    true
}

fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            Command::new("hostname")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "virtues".to_string())
}

/// Close the firewall rules the installer opened, as its manifest lists
/// them (`InstallManifest::firewall`). A rule the owner had open before the
/// install was never listed, so it stays open; an install from before the
/// installer opened any lists none. Each rule is closed on its own, so one
/// that fails leaves the others closed.
fn close_firewall() {
    let rules = crate::install_manifest::get()
        .as_ref()
        .map(|m| m.firewall.clone())
        .unwrap_or_default();
    for rule in rules {
        let ok = match rule.split(':').collect::<Vec<_>>().as_slice() {
            ["firewalld", kind @ ("port" | "service"), what] => {
                let remove = format!("--remove-{kind}={what}");
                // Both, so the rule is gone now and after the next reload.
                let permanent = run_quiet("firewall-cmd", &["--permanent", &remove]);
                let now = run_quiet("firewall-cmd", &[&remove]);
                permanent && now
            }
            ["ufw", what] => run_quiet("ufw", &["delete", "allow", what]),
            _ => false,
        };
        report(ok, &format!("closed the firewall rule {rule}"));
    }
}

/// Run a prepared command, swallowing output; true on exit 0.
fn succeeds(cmd: &mut Command) -> bool {
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

/// Whether `copy` is a folder `tools/move-releases-to-data-disk.sh` made: a
/// real folder holding `releases/` that the script's mount unit mounts, or
/// that [`WEB_DIR`] links to (the script's first version).
fn releases_copy_is_ours(copy: &Path, mount_source: Option<&Path>, web_dir_link: Option<&Path>) -> bool {
    let real_dir = std::fs::symlink_metadata(copy).is_ok_and(|m| m.file_type().is_dir());
    real_dir && copy.join("releases").is_dir() && (mount_source == Some(copy) || web_dir_link == Some(copy))
}

/// Unmount [`WEB_DIR`] and remove [`RELEASES_MOUNT_UNIT`].
fn unmount_releases() {
    unmount_unit(RELEASES_MOUNT_UNIT, Path::new(WEB_DIR));
}

/// Unmount `place` and remove `unit`, which mounts it. This process runs
/// from the releases mount (`/usr/local/bin/virtues` resolves into it), so a
/// plain stop can fail as busy, and the unmount falls back to a lazy one,
/// which detaches it now and frees it when this process exits.
fn unmount_unit(unit: &str, place: &Path) {
    let path = format!("/etc/systemd/system/{unit}");
    run_quiet("systemctl", &["disable", unit]);
    run_quiet("systemctl", &["stop", unit]);
    if is_mount_point(place) {
        run_quiet("umount", &["--lazy", &place.display().to_string()]);
    }
    report(!is_mount_point(place), &format!("unmounted {}", place.display()));
    report(std::fs::remove_file(&path).is_ok(), &format!("removed {path}"));
    crate::service::reload_definitions();
    // A busy stop leaves the unit failed, and systemd lists a failed unit
    // until told to forget it.
    run_quiet("systemctl", &["reset-failed", unit]);
}

fn is_mount_point(dir: &Path) -> bool {
    run_quiet("mountpoint", &["-q", &dir.display().to_string()])
}

/// Remove `dir` when it is a real folder and not a link to one elsewhere.
fn remove_real_dir(dir: &Path) -> bool {
    match std::fs::symlink_metadata(dir) {
        Ok(m) if m.file_type().is_dir() => std::fs::remove_dir_all(dir).is_ok(),
        _ => false,
    }
}

/// Run a command, swallowing output; true on exit 0.
fn run_quiet(bin: &str, args: &[&str]) -> bool {
    Command::new(bin)
        .args(args)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Per-item result line: `✓` on success, `·` when the artifact resisted
/// (already gone, command unavailable) — never a hard failure.
fn report(ok: bool, what: &str) {
    if ok {
        ui::ok(what);
    } else {
        ui::skip(&format!("skipped: {what}"));
    }
}

/// Uninstall on a Mac. The same tiers and confirmation as Linux, over the
/// macOS layout (`tools/virtues-installer/src/platform/macos.rs`): four
/// LaunchDaemons, the release under `/usr/local/share/virtues`, our own
/// Postgres with its cluster and its own account (`database::cluster`), a
/// hidden `_virtues` account, and the console group. Nothing here is shared with anything else
/// on the Mac, so there is no distro Postgres or avahi to leave alone.
mod mac {
    use super::{
        confirmed, data_dir, expected_extra_file, expected_firewall_program, expected_label, expected_postgres_root,
        expected_state_root, models_dir, print_done, refuse, remove_real_dir, report, run_quiet, ui, MANIFEST_COL,
        WEB_DIR,
    };
    use crate::install_manifest::Platform;
    use anyhow::Result;
    use std::path::Path;

    /// The labels the installer loads, in the order to stop them: the server
    /// before the Postgres it needs to shut down cleanly, and the updater
    /// before anything it could start again.
    const LABELS: &[&str] = &[
        "com.virtues.updater",
        "com.virtues.server",
        "com.virtues.embed",
        "com.virtues.postgres",
    ];
    /// The links the installer makes into the release (`download.rs`): the
    /// binaries, the PDF library and the skill binaries. Each is a link, so
    /// it is found even when it already dangles.
    const BINARIES: &[&str] = &[
        "/usr/local/bin/virtues",
        "/usr/local/bin/llama-server",
        "/usr/local/lib/virtues/libpdfium.dylib",
        "/usr/local/libexec/virtues",
    ];
    /// The folder the PDF library's link is in, removed when it is empty.
    const LIB_DIR: &str = "/usr/local/lib/virtues";
    /// The accounts and groups the Mac installer makes, and only these are
    /// ever deleted, whatever the manifest says.
    const ACCOUNTS: &[&str] = &["_virtues", "_virtuespg"];
    /// The updater's log folder, outside the state root because it runs as
    /// root (`UPDATER_LOG` in the installer's `launchd.rs`).
    const UPDATER_LOGS: &str = "/Library/Logs/Virtues";
    use crate::cli::update::SOCKETFILTERFW;

    /// The manifest's labels, then any of [`LABELS`] it does not list, kept to
    /// those with a plist on disk.
    fn labels() -> Vec<String> {
        let mut listed = crate::install_manifest::get().as_ref().map(|m| m.units.clone()).unwrap_or_default();
        // Last, so the server is stopped before the Postgres it uses.
        listed.push(crate::database::cluster::get().unit);
        let mut out: Vec<String> = Vec::new();
        for label in listed.iter().map(String::as_str).chain(LABELS.iter().copied()) {
            let label = crate::service::name(label);
            if !out.contains(&label) {
                out.push(label);
            }
        }
        out.retain(|l| expected_label(l) && crate::service::is_installed(l));
        out
    }

    fn extra_files() -> Vec<String> {
        let mut files = crate::install_manifest::get().as_ref().map(|m| m.extra_files.clone()).unwrap_or_default();
        files.retain(|f| Path::new(f).exists() && expected_extra_file(f, Platform::Macos));
        files
    }

    /// The manifest's firewall entries, `socketfilterfw:<program>` for the
    /// program the installer let through. Updates let each new slot's server
    /// through as well (`update::let_through_firewall`) without rewriting
    /// the manifest, so every slot's server binary is added when the manifest
    /// has any such entry.
    fn firewall_entries() -> Vec<String> {
        let mut rules: Vec<String> = crate::install_manifest::get().as_ref().map(|m| m.firewall.clone()).unwrap_or_default();
        // Every program an update let through since (`update::let_through_firewall`).
        for program in crate::cli::update::firewall_allowed() {
            let rule = format!("socketfilterfw:{program}");
            if !rules.contains(&rule) {
                rules.push(rule);
            }
        }
        if rules.iter().any(|r| r.starts_with("socketfilterfw:")) {
            let releases = crate::cli::slots::SlotLayout::system().releases_dir();
            for slot in std::fs::read_dir(releases).into_iter().flatten().flatten() {
                let rule = format!("socketfilterfw:{}", slot.path().join("virtues").display());
                if !rules.contains(&rule) {
                    rules.push(rule);
                }
            }
        }
        rules
    }

    fn record_exists(kind: &str, name: &str) -> bool {
        run_quiet("dscl", &[".", "-read", &format!("/{kind}/{name}")])
    }

    pub(super) fn run(keep_data: bool, purge_models: bool, force: bool) -> Result<()> {
        let labels = labels();
        let binaries: Vec<&str> =
            BINARIES.iter().copied().filter(|b| std::fs::symlink_metadata(b).is_ok()).collect();
        let files = extra_files();
        let web = Path::new(WEB_DIR).exists();
        let logs = Path::new(UPDATER_LOGS).exists();
        let root = data_dir();
        let data = root.exists() && {
            let expected = expected_state_root(&root, Platform::Macos);
            if !expected {
                refuse(&root);
            }
            expected
        };
        let user = crate::install_manifest::service_user();
        let ours = |name: &str| ACCOUNTS.contains(&name);
        let has_user = ours(user) && record_exists("Users", user);
        let has_group = ours(user) && record_exists("Groups", user);
        let console_group = crate::paths::CONSOLE_GROUP;
        let has_console_group = record_exists("Groups", console_group);
        let cluster = crate::database::cluster::get();
        let pg_cluster = cluster.root.clone().filter(|d| d.exists()).filter(|d| {
            let expected = expected_postgres_root(d, Platform::Macos);
            if !expected {
                refuse(d);
            }
            expected
        });
        let pg_user = cluster.os_user.clone();
        let has_pg_user = ours(&pg_user) && record_exists("Users", &pg_user);
        let has_pg_group = ours(&pg_user) && record_exists("Groups", &pg_user);
        let models = purge_models && data && models_dir().exists();
        let firewall = firewall_entries();

        let nothing = labels.is_empty()
            && binaries.is_empty()
            && files.is_empty()
            && !web
            && !logs
            && !data
            && pg_cluster.is_none()
            && !has_pg_user
            && !has_user
            && !has_console_group
            && firewall.is_empty();
        if nothing {
            ui::skip("nothing to remove — no Virtues install artifacts found");
            return Ok(());
        }

        ui::section("Uninstall");
        println!();
        println!("    The following will be removed from this Mac:");
        println!();
        for label in &labels {
            ui::kv_at(MANIFEST_COL, "LaunchDaemon", &format!("{}  (stopped)", crate::service::definition(label).display()));
        }
        for b in &binaries {
            ui::kv_at(MANIFEST_COL, "binary", b);
        }
        if web {
            ui::kv_at(MANIFEST_COL, "release", &format!("{WEB_DIR}  (web UI, releases, Postgres)"));
        }
        for f in &files {
            ui::kv_at(MANIFEST_COL, "installed file", f);
        }
        if logs {
            ui::kv_at(MANIFEST_COL, "updater log", UPDATER_LOGS);
        }
        if !firewall.is_empty() {
            ui::kv_at(MANIFEST_COL, "firewall", &format!("{}  (what the installer allowed)", firewall.join(", ")));
        }
        if models {
            ui::kv_at(MANIFEST_COL, "GGUF models", &format!("{}  (re-download on reinstall)", models_dir().display()));
        }
        if keep_data {
            println!();
            ui::skip(&format!("kept (--keep-data): {}, the Postgres cluster, the system users", root.display()));
        } else {
            if data {
                ui::kv_at(MANIFEST_COL, "data", &format!("{}  (env, ENCRYPTION KEY, lake)", root.display()));
            }
            if let Some(dir) = &pg_cluster {
                ui::kv_at(MANIFEST_COL, "Postgres", &format!("{}  (the whole cluster)", dir.display()));
            }
            if has_user {
                ui::kv_at(MANIFEST_COL, "system user", user);
            }
            if has_pg_user {
                ui::kv_at(MANIFEST_COL, "system user", &pg_user);
            }
            if has_console_group {
                ui::kv_at(MANIFEST_COL, "group", console_group);
            }
        }

        if !confirmed(force, keep_data) {
            return Ok(());
        }
        println!();

        // ── Stop and remove the LaunchDaemons ───────────────────────────
        for label in &labels {
            // Removed whether or not the stop worked, so launchd doesn't
            // load it again at the next boot.
            let stopped = crate::service::stop(label);
            report(stopped, &format!("stopped {label}"));
            let plist = crate::service::definition(label);
            report(std::fs::remove_file(&plist).is_ok(), &format!("removed {}", plist.display()));
        }

        // ── Files, binaries, the release, the updater's log ─────────────
        for f in &files {
            report(std::fs::remove_file(f).is_ok(), &format!("removed {f}"));
        }
        // Before the release folder goes: the entries name programs in it.
        for rule in &firewall {
            let ok = match rule.split_once(':') {
                Some(("socketfilterfw", program)) if expected_firewall_program(program) => {
                    run_quiet(SOCKETFILTERFW, &["--remove", program])
                }
                _ => false,
            };
            report(ok, &format!("removed the firewall entry {rule}"));
        }
        for bin in &binaries {
            report(std::fs::remove_file(bin).is_ok(), &format!("removed {bin}"));
        }
        // Only when empty: anything else in it is not ours.
        if std::fs::remove_dir(LIB_DIR).is_ok() {
            ui::ok(&format!("removed {LIB_DIR}"));
        }
        if web {
            report(std::fs::remove_dir_all(WEB_DIR).is_ok(), &format!("removed {WEB_DIR}"));
        }
        if logs {
            report(std::fs::remove_dir_all(UPDATER_LOGS).is_ok(), &format!("removed {UPDATER_LOGS}"));
        }
        if models {
            report(
                std::fs::remove_dir_all(models_dir()).is_ok(),
                &format!("removed {} (GGUFs re-download on reinstall)", models_dir().display()),
            );
        }

        // ── Data tier (skipped with --keep-data) ────────────────────────
        if keep_data {
            ui::skip(&format!("kept {} (env, encryption key, lake)", root.display()));
            ui::skip("kept the Postgres cluster and the system users");
        } else {
            if data {
                report(remove_real_dir(&root), &format!("removed {} (env, encryption key, lake)", root.display()));
            }
            if let Some(dir) = &pg_cluster {
                report(remove_real_dir(dir), &format!("removed {} (the Postgres cluster)", dir.display()));
            }
            for (kind, present) in [("Users", has_pg_user), ("Groups", has_pg_group)] {
                if present {
                    report(
                        run_quiet("dscl", &[".", "-delete", &format!("/{kind}/{pg_user}")]),
                        &format!("removed {} '{pg_user}'", if kind == "Users" { "system user" } else { "group" }),
                    );
                }
            }
            if has_user {
                report(run_quiet("dscl", &[".", "-delete", &format!("/Users/{user}")]), &format!("removed system user '{user}'"));
            }
            if has_group {
                report(run_quiet("dscl", &[".", "-delete", &format!("/Groups/{user}")]), &format!("removed group '{user}'"));
            }
            if has_console_group {
                report(
                    run_quiet("dscl", &[".", "-delete", &format!("/Groups/{console_group}")]),
                    &format!("removed group '{console_group}'"),
                );
            }
        }

        print_done(keep_data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_paths_virtues_installs_can_be_deleted() {
        assert!(expected_state_root(Path::new("/var/lib/virtues"), Platform::Linux));
        assert!(expected_state_root(Path::new("/usr/local/var/virtues"), Platform::Macos));
        for wrong in ["/", "/usr", "/etc", "/var/lib", "/home/nick", "/var/lib/virtues/../.."] {
            assert!(!expected_state_root(Path::new(wrong), Platform::Linux), "{wrong}");
            assert!(!expected_postgres_root(Path::new(wrong), Platform::Macos), "{wrong}");
        }
        assert!(expected_postgres_root(Path::new("/var/lib/virtues-postgres"), Platform::Linux));
        assert!(!expected_postgres_root(Path::new("/var/lib/virtues-postgres/data"), Platform::Linux));

        assert!(expected_unit("virtues-postgres.service"));
        assert!(!expected_unit("../../etc/passwd"));
        assert!(!expected_unit("sshd.service"));
        assert!(expected_label("com.virtues.embed"));
        assert!(!expected_label("com.virtues.../../x"));
        assert!(!expected_label("com.apple.screensharing"));

        assert!(expected_extra_file("/Library/LaunchDaemons/com.virtues.server.plist", Platform::Macos));
        assert!(!expected_extra_file("/Library/LaunchDaemons/com.apple.foo.plist", Platform::Macos));
        assert!(!expected_extra_file("/etc/sudoers", Platform::Linux));
        assert!(expected_extra_file("/usr/local/sbin/virtues-firstboot.sh", Platform::Linux));

        assert!(expected_firewall_program("/usr/local/share/virtues/releases/v0.2.0-abc1234/virtues"));
        assert!(!expected_firewall_program("/usr/local/share/virtues/releases/../../../bin/sh/virtues"));
        assert!(!expected_firewall_program("/Applications/Safari.app"));
    }

    #[test]
    fn only_the_move_scripts_releases_copy_is_removed() {
        let root = std::env::temp_dir().join(format!("vir457-{}", std::process::id()));
        let copy = root.join("install");
        let _ = std::fs::remove_dir_all(&root);

        // Missing: nothing to remove, whatever else is there.
        assert!(!releases_copy_is_ours(&copy, Some(&copy), None));

        std::fs::create_dir_all(copy.join("releases")).unwrap();
        assert!(releases_copy_is_ours(&copy, Some(&copy), None), "the mount unit mounts it");
        assert!(releases_copy_is_ours(&copy, None, Some(&copy)), "the first version's link points at it");
        assert!(!releases_copy_is_ours(&copy, None, None), "neither: someone else's folder");
        assert!(!releases_copy_is_ours(&copy, Some(Path::new("/srv/virtues/releases")), None), "the unit mounts another folder");
        assert!(!releases_copy_is_ours(&copy, None, Some(Path::new("/elsewhere"))));

        // A folder of that name without releases in it is not ours.
        std::fs::remove_dir_all(copy.join("releases")).unwrap();
        assert!(!releases_copy_is_ours(&copy, Some(&copy), None));

        // A link in its place is never followed.
        std::fs::remove_dir_all(&copy).unwrap();
        let target = root.join("target");
        std::fs::create_dir_all(target.join("releases")).unwrap();
        std::os::unix::fs::symlink(&target, &copy).unwrap();
        assert!(!releases_copy_is_ours(&copy, Some(&copy), None));

        let _ = std::fs::remove_dir_all(&root);
    }
}
