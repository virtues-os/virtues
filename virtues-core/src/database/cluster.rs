//! The Postgres cluster this server uses: where its programs are, where it
//! listens, and which OS account runs it.
//!
//! A new install bundles Postgres on every system and runs it under its own
//! account, and the installer records that in `install.json`'s `postgres`
//! object (`install_manifest::PostgresManifest`). A Linux box installed
//! before that uses the distro's Postgres, and its manifest has no such
//! object: the programs are on `PATH` (Debian's `/usr/bin` wrappers pick the
//! cluster's major), the socket is `/run/postgresql`, and the account is
//! `postgres`. Existing boxes stay on that.
//!
//! Every caller that runs a Postgres program, names the socket folder or
//! acts as the Postgres account goes through [`get`].
//!
//! The server connects as the role `virtues` by peer auth on the socket in
//! both cases. The two restricted logins (`database::restricted`) take their
//! passwords (`scram-sha-256`) on the socket when Postgres is bundled, since a
//! bundled cluster has no TCP listener, and over TCP to 127.0.0.1 on the
//! distro's, as they always have there.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::install_manifest::{InstallManifest, Platform};

/// The Postgres major the release ships.
const BUNDLED_MAJOR: u32 = 18;

/// What this server's Postgres is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    /// The release's own Postgres, under its own account.
    pub bundled: bool,
    /// The folder its programs are in, or `None` for the distro's, which are
    /// on `PATH`.
    pub bin_dir: Option<PathBuf>,
    /// The folder holding the cluster and its socket, which is ours to
    /// remove. `None` for the distro's.
    pub root: Option<PathBuf>,
    /// The cluster itself. `None` for the distro's.
    pub data_dir: Option<PathBuf>,
    /// The folder its socket is in.
    pub socket_dir: PathBuf,
    /// The OS account it runs as, with a group of the same name. Its
    /// superuser role has the same name.
    pub os_user: String,
    /// Its service (`service::name` reads it on either system).
    pub unit: String,
}

/// This server's cluster, from the install manifest.
pub fn get() -> Cluster {
    resolve(
        crate::install_manifest::get().as_ref(),
        crate::install_manifest::platform(),
        &crate::paths::install_prefix(),
    )
}

fn resolve(manifest: Option<&InstallManifest>, platform: Platform, prefix: &Path) -> Cluster {
    let bundled = manifest.and_then(|m| m.postgres.as_ref()).filter(|pg| pg.bundled);
    // A Mac never has a distro Postgres, so a Mac manifest without the
    // object reads as the bundled defaults.
    if bundled.is_none() && platform == Platform::Linux {
        return Cluster {
            bundled: false,
            bin_dir: None,
            root: None,
            data_dir: None,
            socket_dir: PathBuf::from("/run/postgresql"),
            os_user: "postgres".to_string(),
            unit: "postgresql".to_string(),
        };
    }
    let (default_root, default_user, default_unit) = match platform {
        Platform::Linux => ("/var/lib/virtues-postgres", "virtues-postgres", "virtues-postgres"),
        Platform::Macos => ("/usr/local/var/virtues-postgres", "_virtuespg", "com.virtues.postgres"),
    };
    let root = bundled.and_then(|pg| pg.root.clone()).unwrap_or_else(|| PathBuf::from(default_root));
    Cluster {
        bundled: true,
        bin_dir: Some(
            bundled
                .and_then(|pg| pg.bin_dir.clone())
                .unwrap_or_else(|| prefix.join(format!("share/virtues/postgres/{BUNDLED_MAJOR}/bin"))),
        ),
        socket_dir: bundled.and_then(|pg| pg.socket_dir.clone()).unwrap_or_else(|| root.join("run")),
        data_dir: Some(bundled.and_then(|pg| pg.data_dir.clone()).unwrap_or_else(|| root.join("data"))),
        os_user: bundled.and_then(|pg| pg.os_user.clone()).unwrap_or_else(|| default_user.to_string()),
        unit: bundled.and_then(|pg| pg.unit.clone()).unwrap_or_else(|| default_unit.to_string()),
        root: Some(root),
    }
}

impl Cluster {
    /// A Postgres program (`psql`, `pg_dump`, `pg_restore`, `dropdb`): the
    /// bundled one by its full path, which no `PATH` from `sudo` or launchd
    /// includes, or the distro's by name.
    pub fn tool(&self, name: &str) -> PathBuf {
        match &self.bin_dir {
            Some(dir) => dir.join(name),
            None => PathBuf::from(name),
        }
    }

    /// Arguments that connect a client run as the service user, with no URL,
    /// to the server's database. None for the distro's, whose libpq defaults
    /// to `/run/postgresql` and to the role and database `virtues`, named for
    /// the OS user. The bundled libpq defaults to `/tmp`, and a Mac's service
    /// user is `_virtues`, so all three are named.
    pub fn local_args(&self) -> Vec<String> {
        if !self.bundled {
            return Vec::new();
        }
        vec![
            "-h".to_string(),
            self.socket_dir.display().to_string(),
            "-U".to_string(),
            "virtues".to_string(),
            "-d".to_string(),
            "virtues".to_string(),
        ]
    }

    /// `program` run by root as the Postgres account, which peer auth lets
    /// in as the superuser. On Linux through `runuser`, which needs no sudo
    /// policy; on a Mac through `sudo`, which has no `runuser`.
    pub fn as_superuser(&self, program: &str) -> Command {
        let mut cmd = if cfg!(target_os = "linux") {
            let mut c = Command::new("runuser");
            c.args(["-u", &self.os_user, "--"]);
            c
        } else {
            let mut c = Command::new("sudo");
            c.args(["-u", &self.os_user]);
            c
        };
        cmd.arg(self.tool(program));
        if self.bundled {
            cmd.arg("-h").arg(&self.socket_dir);
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_manifest::PostgresManifest;

    fn with(pg: Option<PostgresManifest>) -> InstallManifest {
        InstallManifest { postgres: pg, ..Default::default() }
    }

    #[test]
    fn a_linux_box_without_the_object_keeps_the_distro_postgres() {
        let prefix = Path::new("/usr/local");
        for manifest in [None, Some(with(None)), Some(with(Some(PostgresManifest::default())))] {
            let c = resolve(manifest.as_ref(), Platform::Linux, prefix);
            assert!(!c.bundled);
            assert_eq!(c.tool("psql"), PathBuf::from("psql"));
            assert_eq!(c.socket_dir, PathBuf::from("/run/postgresql"));
            assert_eq!(c.os_user, "postgres");
            assert_eq!(c.root, None, "the distro's cluster is never ours to remove");
            assert_eq!(c.unit, "postgresql");
            assert!(c.local_args().is_empty());
        }
    }

    #[test]
    fn a_bundled_postgres_is_read_from_the_manifest() {
        // The object the Linux installer writes, moved under /srv.
        let pg = PostgresManifest {
            bundled: true,
            bin_dir: Some("/opt/v/share/virtues/postgres/18/bin".into()),
            root: Some("/srv/virtues-postgres".into()),
            data_dir: Some("/srv/virtues-postgres/data".into()),
            socket_dir: Some("/srv/virtues-postgres/run".into()),
            os_user: Some("virtues-postgres".into()),
            unit: Some("virtues-postgres".into()),
        };
        let c = resolve(Some(&with(Some(pg))), Platform::Linux, Path::new("/usr/local"));
        assert!(c.bundled);
        assert_eq!(c.tool("pg_dump"), PathBuf::from("/opt/v/share/virtues/postgres/18/bin/pg_dump"));
        assert_eq!(c.socket_dir, PathBuf::from("/srv/virtues-postgres/run"));
        assert_eq!(c.root, Some(PathBuf::from("/srv/virtues-postgres")));
        assert_eq!(c.data_dir, Some(PathBuf::from("/srv/virtues-postgres/data")));
        assert_eq!(c.unit, "virtues-postgres");
        assert_eq!(c.local_args(), ["-h", "/srv/virtues-postgres/run", "-U", "virtues", "-d", "virtues"]);
    }

    #[test]
    fn missing_fields_take_each_systems_defaults() {
        let pg = PostgresManifest { bundled: true, ..Default::default() };
        let mac = resolve(Some(&with(Some(pg.clone()))), Platform::Macos, Path::new("/usr/local"));
        assert_eq!(mac.socket_dir, PathBuf::from("/usr/local/var/virtues-postgres/run"));
        assert_eq!(mac.os_user, "_virtuespg");
        assert_eq!(mac.root, Some(PathBuf::from("/usr/local/var/virtues-postgres")));
        assert_eq!(mac.data_dir, Some(PathBuf::from("/usr/local/var/virtues-postgres/data")));
        assert_eq!(mac.unit, "com.virtues.postgres");
        assert_eq!(mac.tool("psql"), PathBuf::from("/usr/local/share/virtues/postgres/18/bin/psql"));
        let linux = resolve(Some(&with(Some(pg))), Platform::Linux, Path::new("/usr/local"));
        assert_eq!(linux.socket_dir, PathBuf::from("/var/lib/virtues-postgres/run"));
        assert_eq!(linux.os_user, "virtues-postgres");
        assert_eq!(resolve(None, Platform::Macos, Path::new("/usr/local")), mac, "a Mac is always bundled");
    }

    #[test]
    fn the_superuser_is_the_postgres_account() {
        let c = resolve(None, Platform::Macos, Path::new("/usr/local"));
        let cmd = c.as_superuser("psql");
        let argv: Vec<String> = std::iter::once(cmd.get_program())
            .chain(cmd.get_args())
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let program = "/usr/local/share/virtues/postgres/18/bin/psql".to_string();
        let socket = "/usr/local/var/virtues-postgres/run".to_string();
        if cfg!(target_os = "linux") {
            assert_eq!(argv, ["runuser", "-u", "_virtuespg", "--", &program, "-h", &socket]);
        } else {
            assert_eq!(argv, ["sudo", "-u", "_virtuespg", &program, "-h", &socket]);
        }
    }
}
