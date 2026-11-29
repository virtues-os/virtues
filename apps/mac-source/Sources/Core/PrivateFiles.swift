import Foundation

/// Keeps `~/.virtues` readable by this user only.
///
/// The queue (`activity.db`) holds copies of Messages, browser history and
/// window titles that macOS keeps behind Full Disk Access, and `call-audio/`
/// holds call recordings. Created with the default umask they come out
/// world-readable (0644 files in a 0755 folder), so any other account or
/// process on the Mac could read what Full Disk Access protects. The folder is
/// 0700 and everything the collector writes in it is 0600.
enum PrivateFiles {
    static let directoryMode: mode_t = 0o700
    static let fileMode: mode_t = 0o600

    /// New files and folders this process creates start private, including the
    /// ones it does not create by hand: SQLite's -wal and -shm, and the
    /// recordings AVAssetWriter writes.
    static func restrictNewFiles() {
        umask(0o077)
    }

    /// Create `~/.virtues` (or a folder inside it) as 0700, and tighten it if
    /// an older collector created it 0755.
    static func ensureDirectory(_ url: URL) throws {
        try FileManager.default.createDirectory(
            at: url, withIntermediateDirectories: true,
            attributes: [.posixPermissions: Int(directoryMode)])
        chmod(url.path, directoryMode)
    }

    /// Make one existing file 0600. A missing file is fine: there is nothing to
    /// protect yet.
    static func restrict(file url: URL) {
        chmod(url.path, fileMode)
    }

    /// Tighten everything an older collector left readable by others. Runs at
    /// every start, so an existing install is fixed on its next launch.
    ///
    /// `bin/` keeps its modes: launchd runs the collector from there, and the
    /// 0700 folder above it already keeps other accounts out. Symbolic links
    /// are skipped so a link inside the folder cannot point the chmod at a file
    /// elsewhere.
    static func secureExisting(root: URL = Config.configDir) {
        let fm = FileManager.default
        guard fm.fileExists(atPath: root.path) else { return }
        chmod(root.path, directoryMode)
        let skip = root.appendingPathComponent("bin").standardizedFileURL.path
        guard let walker = fm.enumerator(
            at: root, includingPropertiesForKeys: [.isSymbolicLinkKey, .isDirectoryKey],
            options: [])
        else { return }
        for case let url as URL in walker {
            if url.standardizedFileURL.path == skip {
                walker.skipDescendants()
                continue
            }
            guard let values = try? url.resourceValues(forKeys: [.isSymbolicLinkKey, .isDirectoryKey]),
                  values.isSymbolicLink != true
            else { continue }
            chmod(url.path, values.isDirectory == true ? directoryMode : fileMode)
        }
    }
}
