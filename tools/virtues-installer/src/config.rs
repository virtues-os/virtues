//! Resolved paths + defaults for an install run.
//!
//! Centralised so we don't sprinkle string literals through every step.
//! Honors the same env-var overrides the bash install.sh respected, so an
//! advanced operator can still pin install prefix / data dir / download
//! base without code changes.

use std::path::PathBuf;

use crate::platform::Layout;

pub struct InstallConfig {
    pub install_prefix: PathBuf,
    pub data_dir: PathBuf,
    /// The platform's [`Layout::platform`], for the few paths and values that
    /// differ by platform.
    pub platform: &'static str,
    /// The platform's [`Layout::service_user`]. Its group has the same name.
    pub service_user: &'static str,
    /// Where Postgres comes from. Pre-flight decides it on Linux.
    pub postgres: PostgresSource,
    /// The platform's [`Layout::postgres_user`], for the bundled Postgres.
    pub postgres_user: &'static str,
    /// The platform's [`Layout::postgres_root`], for the bundled Postgres.
    pub postgres_root: PathBuf,
    /// `--artifacts <dir>`: read the release's assets from this folder,
    /// under the names the release gives them, instead of downloading them.
    pub artifacts_dir: Option<PathBuf>,
    /// `--from-app <login>`: the desktop app started this install for that
    /// login, which joins the console group.
    pub app_login: Option<String>,
    /// `--appliance`: this machine is a dedicated server, so the install also
    /// sets the operating system's policy for one: automatic security
    /// updates and firewall rules on Linux, the application firewall on a
    /// Mac, and a UTF-8 system locale on Linux. Without it each of those is
    /// one line of advice, and a re-run changes none that is already set.
    pub appliance: bool,
    pub github_owner: String,
    pub github_repo: String,
    /// Override the release-asset base URL (defaults to the GitHub
    /// release URL for the resolved tag). Set during dev to point at a
    /// local file server.
    pub download_base: Option<String>,
    /// Either a pinned tag ("v0.1.0") or `None` meaning "latest".
    pub pinned_version: Option<String>,
    /// Base URL for the GGUF model assets. Models live on a dedicated,
    /// stable release tag (they change far less often than code releases,
    /// and re-uploading ~2 GB per code release would be wasteful). The
    /// `.github/workflows/models-release.yml` workflow populates that tag
    /// from vetted upstream GGUFs, with `.sha256` sidecars.
    pub models_base: String,
    /// GGUF file name the embedding sidecar loads: EmbeddingGemma 2 (Q8_0,
    /// stored at its native 768 dims). Must stay in sync with virtues-core's
    /// `inference_report::{EMBED_GGUF, EMBED_GGUF_SHA256}`, which `virtues
    /// upgrade` uses to move installed boxes to it.
    pub embed_gguf: String,
    /// Production environment URLs. Written into the box's env file so
    /// the runtime daemon talks to the real atlas/virtues-api instead of
    /// the localhost dev defaults baked into the box code.
    pub atlas_url: String,
    pub virtues_api_url: String,
}

impl InstallConfig {
    /// The platform's layout, unless `INSTALL_PREFIX` or `DATA_DIR` names
    /// another place.
    pub fn recommended_defaults(layout: &Layout) -> Self {
        Self::at(
            layout,
            std::env::var_os("INSTALL_PREFIX")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(layout.prefix)),
            std::env::var_os("DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(layout.data_dir)),
        )
    }

    /// The defaults, installed at `install_prefix` with its state in
    /// `data_dir`. Tests use it so their paths don't depend on the
    /// environment they run in.
    pub fn at(layout: &Layout, install_prefix: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            install_prefix,
            data_dir,
            platform: layout.platform,
            service_user: layout.service_user,
            postgres: PostgresSource::Bundled,
            postgres_user: layout.postgres_user,
            postgres_root: PathBuf::from(layout.postgres_root),
            artifacts_dir: None,
            app_login: None,
            appliance: false,
            github_owner: std::env::var("VIRTUES_GITHUB_OWNER")
                .unwrap_or_else(|_| "virtues-os".to_string()),
            github_repo: std::env::var("VIRTUES_GITHUB_REPO")
                .unwrap_or_else(|_| "virtues".to_string()),
            download_base: std::env::var("VIRTUES_DOWNLOAD_BASE").ok(),
            pinned_version: None,
            models_base: std::env::var("VIRTUES_MODELS_BASE").unwrap_or_else(|_| {
                format!(
                    "https://github.com/{owner}/{repo}/releases/download/models-1",
                    owner = std::env::var("VIRTUES_GITHUB_OWNER")
                        .unwrap_or_else(|_| "virtues-os".to_string()),
                    repo = std::env::var("VIRTUES_GITHUB_REPO")
                        .unwrap_or_else(|_| "virtues".to_string()),
                )
            }),
            embed_gguf: "embeddinggemma-2-Q8_0.gguf".to_string(),
            atlas_url: "https://atlas.virtues.com".to_string(),
            virtues_api_url: "https://api.virtues.com".to_string(),
        }
    }

    /// pdfium build version re-hosted on the models release (from
    /// bblanchon/pdfium-binaries, BSD-licensed). Version is baked into the
    /// asset name — updates ship under a NEW name + a config bump here,
    /// never replaced in place (same doctrine as the GGUFs).
    pub const PDFIUM_VERSION: &'static str = "7961";

    /// Per-arch pdfium asset name on the models release. The installer is
    /// compiled per-target, so the arch is a compile-time fact.
    pub fn pdfium_asset(&self) -> String {
        #[cfg(target_arch = "aarch64")]
        let arch = "arm64";
        #[cfg(target_arch = "x86_64")]
        let arch = "x64";
        Self::pdfium_asset_for(arch)
    }

    fn pdfium_asset_for(arch: &str) -> String {
        format!("libpdfium-{}-linux-{arch}.so", Self::PDFIUM_VERSION)
    }

    /// Every asset name this installer can fetch from the models release,
    /// across ALL target arches — one release tag serves every box, so the
    /// release must carry the union, not just the current compile target's
    /// slice. Anything fetched through `download::fetch_asset` belongs here;
    /// the release audit test below holds the models release to this list.
    #[cfg(test)]
    pub fn models_release_assets(&self) -> Vec<String> {
        let mut assets = vec![self.embed_gguf.clone()];
        assets.extend(["arm64", "x64"].map(Self::pdfium_asset_for));
        assets
    }

    /// Where libpdfium lands on the box. virtues-core's PDF extractor finds
    /// it via the VIRTUES_PDFIUM_PATH env line (written at install) and via
    /// its VIRTUES_MODELS_DIR/pdfium fallback.
    pub fn pdfium_dir(&self) -> PathBuf {
        self.models_dir().join("pdfium")
    }

    /// On Linux the models release carries libpdfium. The darwin release
    /// tarball carries `libpdfium.dylib` itself, so on a Mac it is reached
    /// through the `current` release slot, like the binaries, and moves with
    /// each release.
    pub fn pdfium_lib_path(&self) -> PathBuf {
        match self.platform {
            "macos" => self.install_prefix.join("lib/virtues/libpdfium.dylib"),
            _ => self.pdfium_dir().join("libpdfium.so"),
        }
    }


    /// The env file's `DATABASE_URL`. For the distro's Postgres, no host
    /// means its default socket and peer auth. The bundled Postgres listens
    /// only on its socket in its own root (`postgres::socket_dir`), and the
    /// server's OS user logs in as the role `virtues` through the cluster's
    /// ident map, so the URL names both. The socket folder is percent-encoded
    /// as the host, the form sqlx and libpq both read, which keeps the value
    /// free of shell characters when the env file is sourced.
    pub fn database_url(&self) -> String {
        match self.postgres {
            PostgresSource::Bundled => format!(
                "postgres://virtues@{}/virtues",
                percent_encode(&self.postgres_root.join("run").display().to_string())
            ),
            PostgresSource::Distro => "postgres:///virtues".to_string(),
        }
    }

    pub fn env_file_path(&self) -> PathBuf {
        self.data_dir.join("virtues.env")
    }

    pub fn binary_path(&self) -> PathBuf {
        self.install_prefix.join("bin/virtues")
    }

    pub fn web_dir(&self) -> PathBuf {
        self.install_prefix.join("share/virtues/web")
    }

    /// The slot-layout root (`share/virtues`) — holds `releases/`, the
    /// `current` flip link, the routing symlinks, and `install.json`.
    pub fn share_virtues_dir(&self) -> PathBuf {
        self.install_prefix.join("share/virtues")
    }

    /// Where the shipped skills (manifests, UI and sources.toml) are on the
    /// box: `share/virtues/skills`, which the installer writes as
    /// `VIRTUES_SKILLS_DIR` and core looks for first (`WELL_KNOWN_SKILLS_DIR`
    /// in `skill_templates`).
    ///
    /// It is a link through `current` to the release slot's `skills/`
    /// (`download::download_binary`).
    ///
    /// Shipped in the release tarball; not baked into the binary, so a box with
    /// no copy here has no shipped skills at all.
    pub fn skills_dir(&self) -> PathBuf {
        self.install_prefix.join("share/virtues/skills")
    }

    /// The writable skills folder: skills you or chat made, and imported packs.
    ///
    /// Separate from [`Self::skills_dir`] because the two have opposite
    /// lifecycles: that one is package data the installer replaces wholesale
    /// on every release, this one is user data that must survive it. Core
    /// reads it from `VIRTUES_SKILL_STATE_DIR`, and its default matches
    /// `skills` under the state root (`skill_templates::state_root`).
    /// [`crate::install::move_skill_state`] moves the folder a server
    /// installed before the rename to skills has at `applets`.
    pub fn skill_state_dir(&self) -> PathBuf {
        self.data_dir.join("skills")
    }

    /// Where the compiled function-action executables land (libexec = helper
    /// binaries not meant for direct user invocation). virtues-core resolves
    /// skill `command[0]` here via `VIRTUES_SKILLS_BIN_DIR` (see
    /// `skill_runner::resolve_program`); the default must match
    /// `WELL_KNOWN_SKILLS_BIN_DIR` in virtues-core. Shipped as `skills-bin/`.
    pub fn skills_bin_dir(&self) -> PathBuf {
        self.install_prefix.join("libexec/virtues")
    }

    /// The llama-server binary that hosts the embedding sidecar. Ships in the
    /// release tarball (built per-arch in our CI at a pinned llama.cpp tag).
    pub fn llama_binary_path(&self) -> PathBuf {
        self.install_prefix.join("bin/llama-server")
    }

    /// Where the GGUFs live on the box. virtues-core reads the same default
    /// via `VIRTUES_MODELS_DIR` for its resolution report.
    pub fn models_dir(&self) -> PathBuf {
        self.data_dir.join("models")
    }

}

/// Where an install's Postgres comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostgresSource {
    /// The build our release ships (`platform::postgres`), every new
    /// install's.
    Bundled,
    /// The distro's packages, which a Linux box installed before the
    /// bundled Postgres keeps (`platform::linux::choose_postgres`).
    Distro,
}

/// Every byte but ASCII letters, digits and `-._~` as `%XX`.
pub(crate) fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{linux::Linux, macos::MacOs, Platform};

    #[test]
    fn each_platform_names_its_database_and_pdfium() {
        let mut linux = InstallConfig::at(&Linux::LAYOUT, "/usr/local".into(), "/var/lib/virtues".into());
        assert_eq!(linux.database_url(), "postgres://virtues@%2Fvar%2Flib%2Fvirtues-postgres%2Frun/virtues");
        linux.postgres = PostgresSource::Distro;
        assert_eq!(linux.database_url(), "postgres:///virtues", "a distro box's URL is the one it always had");
        assert_eq!(linux.pdfium_lib_path(), std::path::Path::new("/var/lib/virtues/models/pdfium/libpdfium.so"));

        let mac = InstallConfig::at(&MacOs::LAYOUT, "/usr/local".into(), "/usr/local/var/virtues".into());
        assert_eq!(mac.database_url(), "postgres://virtues@%2Fusr%2Flocal%2Fvar%2Fvirtues-postgres%2Frun/virtues");
        assert_eq!(mac.pdfium_lib_path(), std::path::Path::new("/usr/local/lib/virtues/libpdfium.dylib"));
    }

    /// Audit the live models release against `models_release_assets`: every
    /// asset must be downloadable WITH its `.sha256` sidecar (fetch_asset
    /// hard-fails on a missing sidecar). Exists because libpdfium was wired
    /// into the install flow without its assets ever being uploaded to
    /// models-1 — every real install then died 404 on its last step while CI
    /// stayed green. Network test: ignored by default, run explicitly by
    /// ci.yml's "Models-release asset audit" step.
    #[tokio::test]
    #[ignore = "network: audits the live models release"]
    async fn models_release_serves_every_expected_asset() {
        // Same provider install main() does — rustls panics on first TLS use
        // without it, and the test binary never runs main().
        let _ = rustls::crypto::ring::default_provider().install_default();

        let cfg = InstallConfig::recommended_defaults(&<Linux as Platform>::LAYOUT);
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .unwrap();
        let mut missing = Vec::new();
        for name in cfg.models_release_assets() {
            for url in [
                format!("{}/{name}", cfg.models_base),
                format!("{}/{name}.sha256", cfg.models_base),
            ] {
                // A 4xx is an asset that is not there, which is what this
                // audit is for. A 5xx or a failed request is GitHub having a
                // moment, so it gets three tries before it counts.
                let mut last = String::new();
                for attempt in 0..3 {
                    if attempt > 0 {
                        tokio::time::sleep(std::time::Duration::from_secs(2 * attempt)).await;
                    }
                    match client.head(&url).send().await {
                        Ok(resp) if resp.status().is_success() => {
                            last.clear();
                            break;
                        }
                        Ok(resp) if resp.status().is_client_error() => {
                            last = format!("HTTP {}", resp.status());
                            break;
                        }
                        Ok(resp) => last = format!("HTTP {}", resp.status()),
                        Err(e) => last = e.to_string(),
                    }
                }
                if !last.is_empty() {
                    missing.push(format!("{url} — {last}"));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "models release is missing assets the installer will 404 on:\n{}",
            missing.join("\n")
        );
    }
}
