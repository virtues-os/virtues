//! The Linux backend: apt or dnf, systemd, useradd and sudoers, and with
//! `--appliance` unattended-upgrades, the firewall and the system locale.
//!
//! Most steps live in `install.rs`, `preflight.rs`, `storage.rs` and
//! `download.rs`, and the bundled Postgres in `platform::postgres`. This
//! file says which of them each install step runs, in the order the Linux
//! install has always run them, and decides where Postgres comes from
//! ([`choose_postgres`]): a new install runs the bundled Postgres as its own
//! `virtues-postgres` account, and a box installed on the distro's Postgres
//! keeps it.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use tokio::process::Command;

use super::postgres as pg;
use super::shell::{command, read_private, strings, write_private, ROOT};
use super::{Layout, Platform};
use crate::config::{InstallConfig, PostgresSource};
use crate::mode::{InferenceMode, ValidationReport};
use crate::steps::{self, run_step, Target};
use crate::{download, install, preflight, storage, ui};

pub(crate) struct Linux {
    target: Target,
    /// Whether this run unpacked a different bundled Postgres build, so a
    /// running one must restart onto it.
    postgres_replaced: AtomicBool,
}

/// What the install manifest on disk says about Postgres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ManifestPostgres {
    /// There is no manifest.
    Missing,
    /// There is a file, but it isn't a manifest this installer can read.
    Unreadable,
    /// A manifest with no `postgres` object: the distro's Postgres, as on
    /// every box installed before the bundled one.
    Distro,
    /// A manifest whose `postgres` object says `"bundled": true`.
    Bundled,
}

/// Read `install.json` for [`choose_postgres`].
pub(crate) fn read_manifest_postgres(path: &Path) -> ManifestPostgres {
    let Ok(bytes) = std::fs::read(path) else {
        return if path.exists() { ManifestPostgres::Unreadable } else { ManifestPostgres::Missing };
    };
    match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(v) if v.is_object() => match v.get("postgres").and_then(|p| p.get("bundled")) {
            Some(serde_json::Value::Bool(true)) => ManifestPostgres::Bundled,
            _ => ManifestPostgres::Distro,
        },
        _ => ManifestPostgres::Unreadable,
    }
}

/// The env file's `DATABASE_URL`, without quotes.
pub(crate) fn env_database_url(env: &str) -> Option<String> {
    env.lines().rev().find_map(|l| {
        let value = l.trim().strip_prefix("DATABASE_URL=")?;
        Some(value.trim().trim_matches('"').trim_matches('\'').to_string())
    })
}

/// Where this install's Postgres comes from, from what is on the machine
/// before anything changes. `None` means nothing on disk settles it and the
/// distro's Postgres has to be asked whether it holds a Virtues database.
///
/// Real boxes run on the distro's Postgres, so every sign of an existing
/// install keeps it, and only a machine with none gets the bundled one:
///
/// 1. A manifest names the bundled Postgres: bundled, a re-run of one.
/// 2. A manifest without a `postgres` object: the distro's. Every box
///    installed before the bundled Postgres has one of these.
/// 3. No readable manifest, and an env file: an install all the same (from
///    before the manifest, or with a damaged one). Its `DATABASE_URL` says
///    which: the bundled socket, or anything else for the distro's.
/// 4. Neither: ask the distro's Postgres ([`distro_has_virtues_db`]).
pub(crate) fn choose_postgres(
    manifest: ManifestPostgres,
    env_url: Option<&str>,
    bundled_socket: &Path,
) -> Option<PostgresSource> {
    match manifest {
        ManifestPostgres::Bundled => Some(PostgresSource::Bundled),
        ManifestPostgres::Distro => Some(PostgresSource::Distro),
        ManifestPostgres::Missing | ManifestPostgres::Unreadable => env_url.map(|url| {
            let socket = bundled_socket.display().to_string();
            if url.contains(&crate::config::percent_encode(&socket)) || url.contains(&socket) {
                PostgresSource::Bundled
            } else {
                PostgresSource::Distro
            }
        }),
    }
}

/// The question [`choose_postgres`] leaves to the distro's Postgres: does a
/// running cluster hold a database named `virtues`? Run as `postgres`, the
/// distro's superuser, as `provision_db` runs it. A machine without that
/// account, without psql, or without a running cluster answers no, which
/// means a new install. A Virtues database in a cluster that isn't running
/// can't be seen, and that box gets the bundled Postgres beside it, which
/// changes nothing in the distro's cluster.
async fn distro_has_virtues_db() -> bool {
    let argv = distro_probe_argv();
    let out = command(&argv).stdin(std::process::Stdio::null()).output().await;
    // A failure to even run it (no sudo) is the same answer as a refusal:
    // nothing here holds a Virtues database.
    out.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "1")
}

fn distro_probe_argv() -> Vec<String> {
    strings(&["sudo", "-n", "-u", "postgres", "psql", "-tAc", "SELECT 1 FROM pg_database WHERE datname='virtues'"])
}

/// A `--dry-run` line for a step that runs only with `--appliance`.
fn appliance(cfg: &InstallConfig, step: &str) -> String {
    if cfg.appliance {
        format!("  • {step}")
    } else {
        format!("  • {step}: advice only, without --appliance")
    }
}

fn useradd_postgres_argv(cfg: &InstallConfig) -> Vec<String> {
    strings(&[
        "useradd",
        "--system",
        "--user-group",
        "--no-create-home",
        "--home-dir",
        &cfg.postgres_root.display().to_string(),
        "--shell",
        "/usr/sbin/nologin",
        cfg.postgres_user,
    ])
}

impl Platform for Linux {
    const LAYOUT: Layout = Layout {
        platform: "linux",
        prefix: "/usr/local",
        data_dir: "/var/lib/virtues",
        service_user: "virtues",
        postgres_user: "virtues-postgres",
        postgres_root: "/var/lib/virtues-postgres",
    };

    fn detect() -> Result<Self> {
        Ok(Self { target: steps::detect()?, postgres_replaced: AtomicBool::new(false) })
    }

    fn dry_run_plan(&self, cfg: &InstallConfig) -> Vec<String> {
        let postgres = match cfg.postgres {
            PostgresSource::Distro => "  • Postgres 18 from the distro (this box already runs on it)".to_string(),
            PostgresSource::Bundled => format!(
                "  • Postgres 18 + pgvector from the release → {}, run as '{}', cluster at {}",
                pg::programs_dir(cfg).display(),
                cfg.postgres_user,
                pg::cluster_dir(cfg).display()
            ),
        };
        vec![
            "  • Inference: this machine's CPU (recommended) or an embedding server you run".to_string(),
            appliance(cfg, "System locale → C.UTF-8 (when not already UTF-8)"),
            "  • System packages (tmux, libgomp, and Postgres only on a box that keeps the distro's)".to_string(),
            postgres,
            appliance(cfg, "Automatic security updates (apt systems)"),
            format!("  • Inference sidecar (CPU only, llama-server): {}", cfg.embed_gguf),
            appliance(cfg, "Hostname → virtues"),
            "  • The server advertises _http._tcp on :8000 itself, under the machine's name".to_string(),
            appliance(cfg, "Firewall, when firewalld or ufw is on: 8000/tcp, mDNS, 51820/udp"),
            "  • System user 'virtues' + data dir + Postgres role/db/pgvector".to_string(),
            format!("  • Virtues binary → {}", cfg.binary_path().display()),
            format!("  • Env file at {}", cfg.env_file_path().display()),
            "  • virtues bringup + systemd unit".to_string(),
        ]
    }

    async fn preflight(&mut self, cfg: &mut InstallConfig) -> Result<()> {
        let t = &self.target;
        ui::ok(&format!("Linux {} · {} {}", t.arch, t.distro, t.distro_version));
        // A box whose operator linked the state root onto another disk
        // (`shell::allow_linked_root` says why a link is fine here).
        if cfg.data_dir.is_symlink() {
            crate::platform::shell::allow_linked_root(&cfg.data_dir);
        }

        let manifest = read_manifest_postgres(&cfg.share_virtues_dir().join("install.json"));
        let env = read_private(&cfg.env_file_path())?;
        let url = env.as_deref().and_then(env_database_url);
        cfg.postgres = match choose_postgres(manifest, url.as_deref(), &pg::socket_dir(cfg)) {
            Some(source) => source,
            None if distro_has_virtues_db().await => PostgresSource::Distro,
            None => PostgresSource::Bundled,
        };
        match cfg.postgres {
            PostgresSource::Distro => ui::ok("Postgres: this box keeps the distro's Postgres it already runs on"),
            PostgresSource::Bundled => ui::ok("Postgres: 18 with pgvector, from the Virtues release"),
        }

        preflight::run(&mut self.target, cfg.postgres == PostgresSource::Distro).await?;

        // Storage quality is decided by the DATA_DIR medium (default
        // /var/lib/virtues, honoring the DATA_DIR env override). It runs
        // inside pre-flight because a slow, lying or NFS disk is exactly the
        // kind of thing the user should learn about before we start
        // provisioning Postgres onto it. Non-blocking, like the rest of
        // pre-flight: it warns with numbers, it never aborts.
        storage::report(&cfg.data_dir).await
    }

    async fn install_packages(&self, cfg: &mut InstallConfig) -> Result<()> {
        install::ensure_utf8_locale(cfg.appliance).await?;
        install::install_deps(&self.target, cfg.postgres == PostgresSource::Distro).await?;
        if cfg.postgres == PostgresSource::Bundled {
            let version = download::resolve_version(cfg, self.target.arch, "linux").await?;
            cfg.pinned_version = Some(version.clone());
            if pg::install_programs(cfg, &version, self.target.arch, "linux").await? {
                self.postgres_replaced.store(true, Ordering::SeqCst);
            }
        }
        Ok(())
    }

    async fn enable_updates(&self, cfg: &InstallConfig) -> Result<()> {
        install::enable_security_updates(&self.target, cfg.appliance).await
    }

    /// No Avahi: the server advertises itself. A box installed with Avahi
    /// keeps it and its service file, and the server leaves the
    /// advertisement to Avahi there (`server::presence` in core).
    async fn configure_network(&self, cfg: &InstallConfig) -> Result<Vec<String>> {
        install::configure_hostname(cfg.appliance).await?;
        install::open_firewall(cfg.appliance).await
    }

    async fn create_service_user(&self, cfg: &InstallConfig) -> Result<()> {
        install::create_user(cfg).await?;
        if cfg.postgres == PostgresSource::Bundled {
            let exists = Command::new("id").args(["-u", cfg.postgres_user]).output().await?;
            if exists.status.success() {
                ui::skip(&format!("System user '{}' already exists", cfg.postgres_user));
            } else {
                run_step(&format!("Create system user '{}'", cfg.postgres_user), command(&useradd_postgres_argv(cfg)))
                    .await?;
            }
            pg::prepare_dirs(cfg).await?;
        }
        Ok(())
    }

    async fn provision_database(&self, cfg: &InstallConfig) -> Result<()> {
        if cfg.postgres == PostgresSource::Distro {
            return install::provision_db().await;
        }
        pg::init_cluster(cfg).await?;
        pg::write_access_rules(cfg).await?;
        let unit_changed =
            write_private(Path::new(install::postgres_unit_path()), &install::postgres_unit(cfg), 0o644, Some(ROOT))?;
        if unit_changed {
            install::systemctl(&["daemon-reload"], "Install the Postgres unit").await?;
        }
        let unit = install::BUNDLED_POSTGRES_UNIT;
        install::systemctl(&["enable", unit], "Enable Postgres").await?;
        // `start` does nothing to a running Postgres. A new build or a new
        // unit needs a restart, which ends the server's sessions (fast
        // shutdown); the server reconnects.
        if unit_changed || self.postgres_replaced.load(Ordering::SeqCst) {
            install::systemctl(&["restart", unit], "Start Postgres on the new build").await?;
        } else {
            install::systemctl(&["start", unit], "Start Postgres").await?;
        }
        pg::wait_ready(cfg).await?;
        // `provision` ends with a reload, which applies new access rules.
        pg::provision(cfg).await
    }

    async fn install_release(&self, cfg: &mut InstallConfig, inference: &InferenceMode) -> Result<()> {
        download::download_binary(cfg, self.target.arch, "linux").await?;
        // After the tarball, provision local inference. Bundled → the portable
        // CPU llama-server sidecar. Manual → nothing (the
        // user's endpoints were validated before anything was installed).
        match inference {
            InferenceMode::Bundled => install::install_inference(cfg).await?,
            InferenceMode::Manual { .. } => {
                ui::skip("Manual inference — skipping local sidecar provisioning")
            }
        }
        // libpdfium — document text extraction. Mode-independent (CPU parse):
        // every path gets it.
        install::install_pdfium(cfg).await
    }

    async fn configure_server(
        &self,
        cfg: &InstallConfig,
        inference: &InferenceMode,
        validation: Option<&ValidationReport>,
        firewall: &[String],
    ) -> Result<()> {
        install::write_install_manifest(cfg, inference, firewall, &install::systemd_units(cfg, inference))?;
        install::write_env_file(cfg, inference, validation).await?;
        install::run_bringup(cfg).await
    }

    async fn register_services(&self, cfg: &InstallConfig, _inference: &InferenceMode) -> Result<()> {
        install::install_systemd_unit(cfg).await?;

        // Start the server on the binary that was just installed.
        //
        // `enable --now` is a NO-OP on a unit that is already active, which is
        // the normal case for a reinstall/upgrade — so the box kept running the
        // OLD binary against a schema `run_bringup` had just migrated forward.
        // Observed on a real upgrade: the previous process stayed alive with
        // its exe showing `/usr/local/bin/virtues (deleted)`, and every applet
        // query failed with `column t.supervise does not exist` (dropped by the
        // migration the new binary shipped) plus `cached plan must not change
        // result type` from the stale connection pool. The install reported
        // success throughout.
        //
        // `enable` (no --now) then `restart` is unconditional: restart starts a
        // stopped unit and replaces a running one, so both fresh installs and
        // upgrades end up on the binary that was just installed.
        install::systemctl(&["enable", "virtues"], "Enable virtues service").await?;
        install::systemctl(&["restart", "virtues"], "Start virtues service on the new binary").await?;
        Ok(())
    }

    async fn verify(&self, cfg: &InstallConfig, inference: &InferenceMode) -> Result<u32> {
        install::health_check(cfg, inference).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linux() -> InstallConfig {
        InstallConfig::at(&Linux::LAYOUT, "/usr/local".into(), "/var/lib/virtues".into())
    }

    fn socket() -> std::path::PathBuf {
        pg::socket_dir(&linux())
    }

    /// Every box running today has a manifest without a `postgres` object,
    /// or an env file from before the manifest, and keeps the distro's
    /// Postgres. Only a machine with no install on it asks the distro's
    /// Postgres, and only one whose Postgres has no Virtues database gets
    /// the bundled one.
    #[test]
    fn an_existing_box_keeps_the_distro_postgres() {
        use ManifestPostgres::*;
        let s = socket();
        let distro_url = Some("postgres:///virtues");
        let bundled_url = linux().database_url();
        assert!(bundled_url.contains("%2Fvar%2Flib%2Fvirtues-postgres%2Frun"));

        assert_eq!(choose_postgres(Distro, None, &s), Some(PostgresSource::Distro));
        assert_eq!(choose_postgres(Distro, Some(&bundled_url), &s), Some(PostgresSource::Distro), "the manifest decides");
        assert_eq!(choose_postgres(Bundled, distro_url, &s), Some(PostgresSource::Bundled));
        assert_eq!(choose_postgres(Bundled, None, &s), Some(PostgresSource::Bundled));

        assert_eq!(choose_postgres(Missing, distro_url, &s), Some(PostgresSource::Distro), "an install from before the manifest");
        assert_eq!(choose_postgres(Unreadable, distro_url, &s), Some(PostgresSource::Distro), "a damaged manifest");
        assert_eq!(choose_postgres(Missing, Some("postgres://virtues@localhost/virtues"), &s), Some(PostgresSource::Distro));
        assert_eq!(choose_postgres(Unreadable, Some(&bundled_url), &s), Some(PostgresSource::Bundled));
        assert_eq!(
            choose_postgres(Missing, Some("postgres:///virtues?host=/var/lib/virtues-postgres/run"), &s),
            Some(PostgresSource::Bundled)
        );

        assert_eq!(choose_postgres(Missing, None, &s), None, "nothing on disk: ask the distro's Postgres");
        assert_eq!(choose_postgres(Unreadable, None, &s), None);
        assert_eq!(
            distro_probe_argv(),
            ["sudo", "-n", "-u", "postgres", "psql", "-tAc", "SELECT 1 FROM pg_database WHERE datname='virtues'"]
        );
    }

    #[test]
    fn the_manifest_on_disk_is_read_for_its_postgres() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("install.json");
        assert_eq!(read_manifest_postgres(&path), ManifestPostgres::Missing);

        // The shape every Linux box installed so far has.
        std::fs::write(&path, r#"{"profile":"bundled","sidecars":["virtues-embed"],"units":["virtues","virtues-embed"],"firewall":[],"data_dir":"/var/lib/virtues"}"#).unwrap();
        assert_eq!(read_manifest_postgres(&path), ManifestPostgres::Distro);

        std::fs::write(&path, r#"{"profile":"bundled","postgres":{"bundled":false}}"#).unwrap();
        assert_eq!(read_manifest_postgres(&path), ManifestPostgres::Distro);

        std::fs::write(&path, r#"{"profile":"bundled","postgres":{"bundled":true,"os_user":"virtues-postgres"}}"#).unwrap();
        assert_eq!(read_manifest_postgres(&path), ManifestPostgres::Bundled);

        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(read_manifest_postgres(&path), ManifestPostgres::Unreadable);
        std::fs::write(&path, "[]").unwrap();
        assert_eq!(read_manifest_postgres(&path), ManifestPostgres::Unreadable);
    }

    #[test]
    fn the_env_files_database_url_is_read_as_written() {
        let env = "# Generated by virtues-installer\nDATABASE_URL=postgres:///virtues\nVIRTUES_ENCRYPTION_KEY=x\n";
        assert_eq!(env_database_url(env).as_deref(), Some("postgres:///virtues"));
        assert_eq!(env_database_url("DATABASE_URL=\"postgres://a@b/c\"\n").as_deref(), Some("postgres://a@b/c"));
        assert_eq!(env_database_url("# DATABASE_URL=nothing\nOTHER=1\n"), None);
    }

    #[test]
    fn the_postgres_account_has_no_login() {
        assert_eq!(
            useradd_postgres_argv(&linux()),
            [
                "useradd",
                "--system",
                "--user-group",
                "--no-create-home",
                "--home-dir",
                "/var/lib/virtues-postgres",
                "--shell",
                "/usr/sbin/nologin",
                "virtues-postgres",
            ]
        );
    }
}
