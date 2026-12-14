//! The served web build as a client fetches it: its manifest and its
//! gzipped tarball.
//!
//! The box's `/api/web-bundle/*` handlers (`virtues-core/src/api/web_bundle.rs`)
//! serve what this crate reads and packs. It is a crate of its own so the CI
//! check that packs a real `pnpm build` and hands it to the shell's apply code
//! compiles these few hundred lines, not the whole server.

use bytes::Bytes;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Manifest filename inside the static build, stamped at build time by
/// `apps/web/scripts/write-bundle-manifest.mjs`.
pub const MANIFEST_NAME: &str = ".virtues-bundle.json";

/// Outcome of reading the manifest out of a served build.
#[derive(Debug, PartialEq)]
pub enum ManifestRead {
    /// The manifest, verbatim.
    Found(serde_json::Value),
    /// No static build here. A real state, not a failure: headless installs
    /// have none, and dev boxes serve the UI from vite instead.
    Absent,
    /// A manifest exists but is not valid JSON — a broken build, worth saying
    /// so loudly rather than reporting "no bundle" and looking normal.
    Malformed,
}

/// Read `.virtues-bundle.json` out of a served build directory.
pub fn read_manifest(dir: &Path) -> ManifestRead {
    let path = dir.join(MANIFEST_NAME);
    let Ok(body) = std::fs::read_to_string(&path) else {
        return ManifestRead::Absent;
    };
    match serde_json::from_str::<serde_json::Value>(&body) {
        Ok(v) => ManifestRead::Found(v),
        Err(e) => {
            tracing::warn!("web-bundle manifest at {} is not valid JSON: {e}", path.display());
            ManifestRead::Malformed
        }
    }
}

/// The last tarball built, keyed by the build's real path and `contentHash`.
pub struct TarballCache {
    entry: Mutex<Option<CachedTarball>>,
}

struct CachedTarball {
    dir: PathBuf,
    content_hash: String,
    bytes: Bytes,
}

impl TarballCache {
    pub const fn new() -> Self {
        Self { entry: Mutex::new(None) }
    }

    /// The tarball of the build at `dir`, or `None` when there is no build.
    ///
    /// `dir` is resolved ONCE, and the manifest and the walk both read the
    /// resolved path. On a box `STATIC_DIR` runs through the `current` slot
    /// link, and an update can flip that link mid-request; reading the
    /// manifest through one target and the files through another would ship
    /// a tarball whose hash matches neither build.
    ///
    /// A build with no `contentHash` is served but never cached: without the
    /// hash there is no telling a rebuild from the build already cached.
    pub fn get_or_build(&self, dir: &Path) -> anyhow::Result<Option<Bytes>> {
        let dir = match std::fs::canonicalize(dir) {
            Ok(d) if d.is_dir() => d,
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(anyhow::anyhow!("resolve {}: {e}", dir.display())),
        };

        let hash = content_hash(&dir);
        if let Some(hash) = &hash {
            let entry = self.entry.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(c) = entry.as_ref().filter(|c| c.dir == dir && &c.content_hash == hash) {
                return Ok(Some(c.bytes.clone()));
            }
        }

        let bytes = Bytes::from(build_tarball_bytes(&dir)?);

        // Cache only if the build did not change under the walk: the hash
        // read before must still be the hash after, or these bytes belong to
        // neither.
        if let Some(hash) = hash.filter(|h| content_hash(&dir).as_ref() == Some(h)) {
            *self.entry.lock().unwrap_or_else(|p| p.into_inner()) = Some(CachedTarball {
                dir,
                content_hash: hash,
                bytes: bytes.clone(),
            });
        }
        Ok(Some(bytes))
    }
}

/// The build's `contentHash`, when its manifest has one.
pub fn content_hash(dir: &Path) -> Option<String> {
    match read_manifest(dir) {
        ManifestRead::Found(v) => v.get("contentHash")?.as_str().map(str::to_owned),
        ManifestRead::Absent | ManifestRead::Malformed => None,
    }
}

/// Tar + gzip `dir`, with paths relative to it so a client unpacks into its own
/// bundle directory without a leading component to strip.
///
/// The `.br` and `.gz` siblings the web build writes beside each asset (for
/// the box's own precompressed serving) are skipped: a phone unpacks and
/// serves the originals from disk, so shipping them would triple every OTA
/// for nothing.
/// Symlinks are skipped too, which is why `write-bundle-manifest.mjs` refuses
/// a build that contains one: its hash would cover a file no client receives.
pub fn build_tarball_bytes(dir: &Path) -> anyhow::Result<Vec<u8>> {
    use flate2::{write::GzEncoder, Compression};

    let encoder = GzEncoder::new(Vec::new(), Compression::default());
    let mut builder = tar::Builder::new(encoder);
    builder.follow_symlinks(false);
    append_tree(&mut builder, dir, Path::new(""))?;
    let encoder = builder.into_inner()?;
    Ok(encoder.finish()?)
}

fn append_tree<W: std::io::Write>(
    builder: &mut tar::Builder<W>,
    root: &Path,
    rel: &Path,
) -> anyhow::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(root.join(rel))?.collect::<Result<_, _>>()?;
    // Deterministic order, so two tarballs of one build are byte-identical.
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        let rel_path = rel.join(&name);
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            builder.append_dir(&rel_path, entry.path())?;
            append_tree(builder, root, &rel_path)?;
        } else if rel_path.extension().is_some_and(|ext| ext == "gz" || ext == "br") {
            continue;
        } else {
            builder.append_path_with_name(entry.path(), &rel_path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp() -> PathBuf {
        // A counter as well as the clock: macOS clocks tick in microseconds,
        // and one test can ask for two directories inside one tick.
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let d = std::env::temp_dir().join(format!(
            "virtues-webbundle-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn absent_manifest_is_a_state_not_an_error() {
        // A headless box, or a dev box serving the UI from vite. The client
        // must read this as "nothing to update from", never as a retryable
        // failure — so it is distinct from Malformed.
        assert_eq!(read_manifest(&tmp()), ManifestRead::Absent);
    }

    #[test]
    fn malformed_manifest_is_distinguished_from_absent() {
        let d = tmp();
        fs::write(d.join(MANIFEST_NAME), "{not json").unwrap();
        assert_eq!(read_manifest(&d), ManifestRead::Malformed);
    }

    #[test]
    fn reads_a_real_manifest_verbatim() {
        let d = tmp();
        fs::write(
            d.join(MANIFEST_NAME),
            r#"{"version":"0.3.0","sha":"abc1234","channel":"stable",
                "minShellVersion":1,"contentHash":"f9f5785de8567c67"}"#,
        )
        .unwrap();
        let ManifestRead::Found(v) = read_manifest(&d) else {
            panic!("expected Found");
        };
        assert_eq!(v["contentHash"], "f9f5785de8567c67");
        assert_eq!(v["minShellVersion"], 1);
    }

    #[test]
    fn tarball_round_trips_the_served_build() {
        let src = tmp();
        fs::write(src.join("index.html"), "<html>box</html>").unwrap();
        fs::create_dir_all(src.join("_app")).unwrap();
        fs::write(src.join("_app/chunk.js"), "console.log(1)").unwrap();
        // The box's precompressed sibling — served by the box, never shipped.
        fs::write(src.join("_app/chunk.js.gz"), "not really gzip").unwrap();
        fs::write(src.join("_app/chunk.js.br"), "not really brotli").unwrap();
        fs::write(src.join(MANIFEST_NAME), r#"{"contentHash":"deadbeef"}"#).unwrap();

        let gz = build_tarball_bytes(&src).expect("tarball");

        let dest = tmp();
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&gz[..]));
        archive.unpack(&dest).unwrap();

        assert_eq!(fs::read_to_string(dest.join("index.html")).unwrap(), "<html>box</html>");
        assert_eq!(fs::read_to_string(dest.join("_app/chunk.js")).unwrap(), "console.log(1)");
        for sibling in ["_app/chunk.js.gz", "_app/chunk.js.br"] {
            assert!(!dest.join(sibling).exists(), "precompressed siblings must not ride in the OTA tarball: {sibling}");
        }
        // The manifest must ride inside, so an unpacked bundle carries its own
        // identity and a client never has to remember what it downloaded.
        assert!(dest.join(MANIFEST_NAME).is_file(), "manifest travels in the archive");
    }

    #[test]
    fn tarball_is_cached_by_content_hash() {
        let src = tmp();
        fs::write(src.join("index.html"), "<html>one</html>").unwrap();
        fs::write(src.join(MANIFEST_NAME), r#"{"contentHash":"aaaa"}"#).unwrap();
        let cache = TarballCache::new();

        let first = cache.get_or_build(&src).unwrap().expect("a build");
        let again = cache.get_or_build(&src).unwrap().expect("a build");
        assert_eq!(first.as_ptr(), again.as_ptr(), "same hash serves the cached bytes");

        fs::write(src.join("index.html"), "<html>two</html>").unwrap();
        fs::write(src.join(MANIFEST_NAME), r#"{"contentHash":"bbbb"}"#).unwrap();
        let rebuilt = cache.get_or_build(&src).unwrap().expect("a build");
        assert_ne!(first, rebuilt, "a new hash rebuilds");
    }

    #[test]
    fn tarball_without_a_hash_is_rebuilt_every_time() {
        let src = tmp();
        fs::write(src.join("index.html"), "<html>one</html>").unwrap();
        let cache = TarballCache::new();
        let first = cache.get_or_build(&src).unwrap().expect("a build");
        let again = cache.get_or_build(&src).unwrap().expect("a build");
        assert_ne!(first.as_ptr(), again.as_ptr());
    }

    #[test]
    fn missing_build_is_none_not_an_error() {
        let cache = TarballCache::new();
        assert!(cache.get_or_build(&tmp().join("nope")).unwrap().is_none());
    }

    /// The walk reads the directory the link pointed at when the request
    /// began, not wherever it points by the time each file is read.
    #[cfg(unix)]
    #[test]
    fn tarball_reads_through_the_link_once() {
        let root = tmp();
        let a = root.join("a");
        fs::create_dir_all(&a).unwrap();
        fs::write(a.join("index.html"), "a").unwrap();
        fs::write(a.join(MANIFEST_NAME), r#"{"contentHash":"a"}"#).unwrap();
        let link = root.join("current");
        std::os::unix::fs::symlink(&a, &link).unwrap();

        let gz = TarballCache::new().get_or_build(&link).unwrap().expect("a build");
        let dest = tmp();
        tar::Archive::new(flate2::read::GzDecoder::new(&gz[..])).unpack(&dest).unwrap();
        assert_eq!(fs::read_to_string(dest.join("index.html")).unwrap(), "a");
    }

    /// The box half of the real-pipeline CI test (`ci.yml`, "OTA pipeline").
    /// With `OTA_BUILD_DIR` set to a real `pnpm build`, writes the tarball the
    /// box would serve to `OTA_TARBALL_OUT`, for the shell's
    /// `real_box_bundle_applies` to unpack. Without it, there is nothing to do.
    #[test]
    fn real_build_tarball_for_the_shell() {
        let Ok(build_dir) = std::env::var("OTA_BUILD_DIR") else {
            return;
        };
        let out = std::env::var("OTA_TARBALL_OUT").expect("Set OTA_TARBALL_OUT along with OTA_BUILD_DIR");
        let bytes = TarballCache::new()
            .get_or_build(Path::new(&build_dir))
            .expect("tarball")
            .expect("OTA_BUILD_DIR holds no build");
        assert!(
            content_hash(&fs::canonicalize(&build_dir).unwrap()).is_some(),
            "the build carries no manifest contentHash"
        );
        fs::write(&out, &bytes).unwrap();
        eprintln!("wrote {} bytes to {out}", bytes.len());
    }
}
