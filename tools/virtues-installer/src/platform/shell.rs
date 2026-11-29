//! Running commands and writing files for the platform backends.
//!
//! Each command a backend runs is built first as an argument list by a
//! function its tests check, then run by one of these wrappers.

use std::ffi::CString;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{anyhow, bail, Context, Result};
use tokio::process::Command;

use crate::ui;

pub(crate) fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

pub(crate) fn command(argv: &[String]) -> Command {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]);
    cmd
}

/// `argv` run as `user`, from `dir`: a working folder that account can
/// read, which the login's home that sudo was run from often isn't.
pub(crate) fn as_user(user: &str, dir: &Path, argv: &[String]) -> Command {
    let mut cmd = Command::new("sudo");
    cmd.args(["-u", user]).args(argv).current_dir(dir);
    cmd
}

pub(crate) fn shell_argv(script: &str) -> Vec<String> {
    strings(&["/bin/sh", "-c", script])
}

/// `s` as one single-quoted shell word.
pub(crate) fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub(crate) async fn succeeds(mut cmd: Command) -> bool {
    cmd.stdin(std::process::Stdio::null())
        .output()
        .await
        .is_ok_and(|o| o.status.success())
}

/// A command's standard output when it succeeds. `None` means it couldn't
/// be read, and each caller says so in what it reports.
pub(crate) async fn output(argv: &[String]) -> Option<String> {
    let out = command(argv).stdin(std::process::Stdio::null()).output().await.ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Run a short command without a spinner of its own. On failure, the error
/// says what it was doing and what the command printed.
pub(crate) async fn run_quiet(argv: &[&str], what: &str) -> Result<()> {
    let out = command(&strings(argv)).stdin(std::process::Stdio::null()).output().await?;
    if out.status.success() {
        return Ok(());
    }
    bail!(
        "{what} failed (`{}`: {}). Run the installer again, and if it fails the same way, fix what that says first.",
        argv.join(" "),
        String::from_utf8_lossy(&out.stderr).trim()
    )
}

/// Run each command in turn under one line of output.
pub(crate) async fn run_all(label: &str, argvs: &[Vec<String>]) -> Result<()> {
    for argv in argvs {
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        run_quiet(&argv, label).await?;
    }
    ui::ok(label);
    Ok(())
}

/// A file or folder's owner, by number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    pub uid: u32,
    pub gid: u32,
}

pub(crate) const ROOT: Owner = Owner { uid: 0, gid: 0 };

/// `user`'s uid and `group`'s gid.
pub(crate) fn owner(user: &str, group: &str) -> Result<Owner> {
    let u = CString::new(user).context("a user name has no NUL")?;
    let g = CString::new(group).context("a group name has no NUL")?;
    // SAFETY: both take a NUL-terminated name and return a pointer into
    // static storage, or null, which is checked before it is read.
    let pw = unsafe { libc::getpwnam(u.as_ptr()) };
    if pw.is_null() {
        bail!("There is no account named {user}. Run the installer again, which makes it.");
    }
    let gr = unsafe { libc::getgrnam(g.as_ptr()) };
    if gr.is_null() {
        bail!("There is no group named {group}. Run the installer again, which makes it.");
    }
    // SAFETY: both pointers were checked for null above.
    Ok(Owner { uid: unsafe { (*pw).pw_uid }, gid: unsafe { (*gr).gr_gid } })
}

fn link_refusal(path: &Path) -> anyhow::Error {
    anyhow!(
        "{} is a link, and the installer changes only real files and folders there, so it changed \
         nothing through it. Remove the link, then run the installer again.",
        path.display()
    )
}

/// The one folder that may be a link ([`allow_linked_root`]).
static LINKED_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Let `root`, the state root, be a link. Only the Linux backend calls it,
/// for a box whose operator linked the state root onto another disk. Every
/// helper here refuses a link in the last part of a path, because on a Mac
/// the service account could put one there to send root elsewhere. On Linux
/// that account has sudo and gains nothing from a link, and the state root's
/// parent (`/var/lib`) is root's, so nobody else can put one there.
pub(crate) fn allow_linked_root(root: &Path) {
    let _ = LINKED_ROOT.set(root.to_path_buf());
}

fn may_be_link(path: &Path) -> bool {
    LINKED_ROOT.get().is_some_and(|root| root == path)
}

/// Refuse `path` if it is a link. A missing path is fine.
pub(crate) fn refuse_link(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() && !may_be_link(path) => Err(link_refusal(path)),
        _ => Ok(()),
    }
}

fn cpath(p: &Path) -> Result<CString> {
    CString::new(p.as_os_str().as_bytes()).with_context(|| format!("{} has a NUL in it", p.display()))
}

/// Open `path` as a folder, refusing a link in its last part. Callers pass
/// a folder whose parent another account can't change, so the last part is
/// the only one that could be swapped.
fn open_dir(path: &Path) -> Result<OwnedFd> {
    let c = cpath(path)?;
    let nofollow = if may_be_link(path) { 0 } else { libc::O_NOFOLLOW };
    // SAFETY: `c` is NUL-terminated, and the descriptor is owned below.
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | nofollow | libc::O_CLOEXEC) };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        if nofollow != 0 && (path.is_symlink() || e.raw_os_error() == Some(libc::ELOOP)) {
            return Err(link_refusal(path));
        }
        return Err(e).with_context(|| format!("opening {}", path.display()));
    }
    // SAFETY: `fd` was just opened and nothing else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// `name` in the folder `dir`, opened with `flags` and never through a link.
/// `None` when it doesn't exist.
fn open_in(dir: &OwnedFd, name: &CString, flags: libc::c_int, mode: libc::c_uint, shown: &Path) -> Result<Option<File>> {
    // SAFETY: `dir` is an open folder and `name` is NUL-terminated.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC, mode) };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        return match e.raw_os_error() {
            Some(libc::ENOENT) => Ok(None),
            Some(libc::ELOOP) => Err(link_refusal(shown)),
            _ => Err(e).with_context(|| format!("opening {}", shown.display())),
        };
    }
    // SAFETY: `fd` was just opened and nothing else owns it.
    Ok(Some(File::from(unsafe { OwnedFd::from_raw_fd(fd) })))
}

fn split(path: &Path) -> Result<(&Path, CString)> {
    let parent = path.parent().ok_or_else(|| anyhow!("{} has no folder", path.display()))?;
    let name = path.file_name().ok_or_else(|| anyhow!("{} has no name", path.display()))?;
    Ok((parent, CString::new(name.as_bytes()).context("a file name has no NUL")?))
}

/// Make `path` a real folder with `mode` and `owner`, never through a link.
/// Its parent must exist, and only root may change the parent.
pub(crate) fn ensure_dir(path: &Path, mode: u32, owner: Owner) -> Result<()> {
    refuse_link(path)?;
    match fs::create_dir(path) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
            return Err(e).with_context(|| format!("creating {}", path.display()));
        }
        _ => {}
    }
    // A link put there after the check is refused here.
    let dir = File::from(open_dir(path)?);
    std::os::unix::fs::fchown(&dir, Some(owner.uid), Some(owner.gid))
        .with_context(|| format!("giving {} to uid {}", path.display(), owner.uid))?;
    dir.set_permissions(fs::Permissions::from_mode(mode))
        .with_context(|| format!("chmod {mode:o} {}", path.display()))
}

/// The file at `path`, never read through a link. `None` when it, or its
/// folder, doesn't exist.
pub(crate) fn read_private(path: &Path) -> Result<Option<String>> {
    let (parent, name) = split(path)?;
    if fs::symlink_metadata(parent).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(None);
    }
    let dir = open_dir(parent)?;
    let Some(mut file) = open_in(&dir, &name, libc::O_RDONLY, 0, path)? else {
        return Ok(None);
    };
    let mut body = String::new();
    file.read_to_string(&mut body).with_context(|| format!("reading {}", path.display()))?;
    Ok(Some(body))
}

/// Write `body` to `path` with `mode` and, when given, `owner`, unless it
/// already holds exactly that. Returns whether it wrote. It works inside the
/// folder it opened, never through a link: a link at `path` is refused, and
/// the new file is made beside it by name, so nothing in its place can
/// redirect it, then renamed over the old one, so a reader never sees half
/// a file.
pub(crate) fn write_private(path: &Path, body: &str, mode: u32, owner: Option<Owner>) -> Result<bool> {
    let (parent, name) = split(path)?;
    let dir = open_dir(parent)?;
    let fix = |file: &File| -> Result<()> {
        if let Some(o) = owner {
            std::os::unix::fs::fchown(file, Some(o.uid), Some(o.gid))
                .with_context(|| format!("giving {} to uid {}", path.display(), o.uid))?;
        }
        file.set_permissions(fs::Permissions::from_mode(mode))
            .with_context(|| format!("chmod {mode:o} {}", path.display()))
    };
    if let Some(mut old) = open_in(&dir, &name, libc::O_RDONLY, 0, path)? {
        let mut current = String::new();
        if old.read_to_string(&mut current).is_ok() && current == body {
            fix(&old)?;
            return Ok(false);
        }
    }
    let tmp = CString::new(format!(".{}.virtues-installer.new", name.to_string_lossy())).expect("no NUL");
    // SAFETY: `dir` is an open folder and `tmp` is NUL-terminated. A stale
    // temp file from an aborted run goes; a missing one is fine.
    unsafe { libc::unlinkat(dir.as_raw_fd(), tmp.as_ptr(), 0) };
    let mut file = open_in(&dir, &tmp, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL, 0o600, path)?
        .ok_or_else(|| anyhow!("couldn't create a file beside {}", path.display()))?;
    file.write_all(body.as_bytes()).with_context(|| format!("writing {}", path.display()))?;
    file.sync_all().ok();
    fix(&file)?;
    // SAFETY: both names are NUL-terminated and relative to the open `dir`.
    if unsafe { libc::renameat(dir.as_raw_fd(), tmp.as_ptr(), dir.as_raw_fd(), name.as_ptr()) } != 0 {
        let e = std::io::Error::last_os_error();
        unsafe { libc::unlinkat(dir.as_raw_fd(), tmp.as_ptr(), 0) };
        return Err(e).with_context(|| format!("writing {}", path.display()));
    }
    Ok(true)
}

/// A download on its way to `dest`, in a folder the service account may own
/// (the models folder). Root writes it inside the folder it opened and never
/// through a link, as [`write_private`] does: the folder is opened without
/// following a link, the new file is made there by name and must not exist
/// yet, and it is renamed over `dest` inside that same folder. A link the
/// service account puts at any of those names is refused or replaced, never
/// written through.
pub(crate) struct Staged {
    dir: OwnedFd,
    part: CString,
    name: CString,
    file: File,
    dest: std::path::PathBuf,
}

impl Staged {
    /// Start a download to `dest`, whose folder exists. `None` when `dest`
    /// is already a real file with something in it.
    pub(crate) fn begin(dest: &Path) -> Result<Option<Staged>> {
        let (parent, name) = split(dest)?;
        let dir = open_dir(parent)?;
        // O_NONBLOCK: a pipe at this name must not hold the open.
        if let Some(old) = open_in(&dir, &name, libc::O_RDONLY | libc::O_NONBLOCK, 0, dest)? {
            let meta = old.metadata().with_context(|| format!("reading {}", dest.display()))?;
            if meta.is_file() && meta.len() > 0 {
                return Ok(None);
            }
            // Said now, since the rename at the end can't replace a folder
            // and would fail only after the whole download.
            if meta.is_dir() {
                bail!("{} is a folder, and the download goes in a file of that name. Remove the folder, then run the installer again.", dest.display());
            }
        }
        let part = split(&dest.with_extension("part"))?.1;
        // SAFETY: `dir` is an open folder and `part` is NUL-terminated. What
        // an aborted run left goes; a missing one is fine.
        unsafe { libc::unlinkat(dir.as_raw_fd(), part.as_ptr(), 0) };
        let file = open_in(&dir, &part, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL, 0o644, dest)?
            .ok_or_else(|| anyhow!("couldn't create a file beside {}", dest.display()))?;
        Ok(Some(Staged { dir, part, name, file, dest: dest.to_path_buf() }))
    }

    pub(crate) fn file(&mut self) -> &mut File {
        &mut self.file
    }

    /// Put the finished download at `dest`.
    pub(crate) fn install(self) -> Result<()> {
        self.file.sync_all().ok();
        // SAFETY: both names are NUL-terminated and relative to the open `dir`.
        if unsafe { libc::renameat(self.dir.as_raw_fd(), self.part.as_ptr(), self.dir.as_raw_fd(), self.name.as_ptr()) } != 0 {
            let e = std::io::Error::last_os_error();
            let dest = self.dest.clone();
            self.discard();
            return Err(e).with_context(|| format!("install {}", dest.display()));
        }
        Ok(())
    }

    /// Remove the unfinished download.
    pub(crate) fn discard(self) {
        // SAFETY: `dir` is an open folder and `part` is NUL-terminated.
        unsafe { libc::unlinkat(self.dir.as_raw_fd(), self.part.as_ptr(), 0) };
    }
}

/// Give the tree at `top` to `owner`, leaving out `prune` and everything
/// under it. The service account can write in this tree, and the server may
/// be running in it, so root changes only what it has opened and looked at:
///
/// - Every folder is opened by name inside its open parent, never through a
///   link, and the walk goes on from that open folder. A folder swapped for a
///   link meanwhile is not followed.
/// - A file is opened the same way and given away through the open file, and
///   only when it has one name. The service account can hard-link a
///   root-owned file on the same volume into its own tree (macOS has no
///   `protected_hardlinks`, and a Linux host can turn it off), and a `chown`
///   there would give that file away. A file with one name in this tree
///   belongs here.
/// - Links, sockets and pipes are left as they are. Changing one means
///   naming it, and a name can be swapped between the look and the change.
///   The service account can replace any of them in a folder it owns.
/// - Whatever disappears during the walk is skipped. The server makes and
///   removes files while an install over the top runs.
pub(crate) fn give_tree(top: &Path, prune: Option<&Path>, owner: Owner) -> Result<()> {
    let dir = open_dir(top)?;
    walk(&dir, top, prune, &mut |fd, path| give_open(fd, path, owner))
}

/// Call `give` with `dir` and with every folder and single-name file under
/// it, each one open, as [`give_tree`] describes.
fn walk(dir: &OwnedFd, path: &Path, prune: Option<&Path>, give: &mut dyn FnMut(&OwnedFd, &Path) -> Result<()>) -> Result<()> {
    give(dir, path)?;
    for name in names_in(dir, path)? {
        let child = path.join(std::ffi::OsStr::from_bytes(name.as_bytes()));
        if prune == Some(child.as_path()) {
            continue;
        }
        let Some(st) = stat_in(dir, &name, &child)? else { continue };
        match st.st_mode & libc::S_IFMT {
            libc::S_IFDIR => {
                if let Some(sub) = open_or_gone(dir, &name, libc::O_RDONLY | libc::O_DIRECTORY, &child)? {
                    walk(&sub, &child, prune, give)?;
                }
            }
            libc::S_IFREG => {
                // O_NONBLOCK: a pipe put at this name after the look above
                // must not hold the open.
                if let Some(file) = open_or_gone(dir, &name, libc::O_RDONLY | libc::O_NONBLOCK, &child)? {
                    let st = stat_open(&file, &child)?;
                    if st.st_mode & libc::S_IFMT == libc::S_IFREG && st.st_nlink == 1 {
                        give(&file, &child)?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Give what `fd` has open to `owner`, unless it is theirs already.
fn give_open(fd: &OwnedFd, path: &Path, owner: Owner) -> Result<()> {
    let st = stat_open(fd, path)?;
    if st.st_uid == owner.uid && st.st_gid == owner.gid {
        return Ok(());
    }
    // SAFETY: `fd` is open.
    if unsafe { libc::fchown(fd.as_raw_fd(), owner.uid, owner.gid) } != 0 {
        return Err(std::io::Error::last_os_error()).with_context(|| format!("giving {} to uid {}", path.display(), owner.uid));
    }
    Ok(())
}

fn stat_open(fd: &OwnedFd, shown: &Path) -> Result<libc::stat> {
    // SAFETY: `st` is a plain struct fstat fills, and `fd` is open.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
        return Err(std::io::Error::last_os_error()).with_context(|| format!("reading {}", shown.display()));
    }
    Ok(st)
}

/// What `name` in the open folder `dir` is, without following a link.
/// `None` when it is gone.
fn stat_in(dir: &OwnedFd, name: &CString, shown: &Path) -> Result<Option<libc::stat>> {
    // SAFETY: `st` is a plain struct fstatat fills, `dir` is open and `name`
    // is NUL-terminated.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstatat(dir.as_raw_fd(), name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        let e = std::io::Error::last_os_error();
        return match e.raw_os_error() {
            Some(libc::ENOENT) => Ok(None),
            _ => Err(e).with_context(|| format!("reading {}", shown.display())),
        };
    }
    Ok(Some(st))
}

/// `name` in the open folder `dir`, opened with `flags` and never through a
/// link. `None` when it is gone, or is no longer what the caller saw there (a
/// link now, or not a folder), which is for the caller the same as gone.
fn open_or_gone(dir: &OwnedFd, name: &CString, flags: libc::c_int, shown: &Path) -> Result<Option<OwnedFd>> {
    // SAFETY: `dir` is an open folder and `name` is NUL-terminated.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        return match e.raw_os_error() {
            // ENXIO: a socket, or a pipe nobody is writing to.
            Some(libc::ENOENT | libc::ELOOP | libc::ENOTDIR | libc::ENXIO) => Ok(None),
            _ => Err(e).with_context(|| format!("opening {}", shown.display())),
        };
    }
    // SAFETY: `fd` was just opened and nothing else owns it.
    Ok(Some(unsafe { OwnedFd::from_raw_fd(fd) }))
}

/// Every name in the open folder `dir`, without `.` and `..`.
fn names_in(dir: &OwnedFd, shown: &Path) -> Result<Vec<CString>> {
    // fdopendir takes over the descriptor it is given, so it gets a copy.
    // SAFETY: `dir` is open.
    let copy = unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
    if copy < 0 {
        return Err(std::io::Error::last_os_error()).with_context(|| format!("listing {}", shown.display()));
    }
    // SAFETY: `copy` is an open folder that nothing else owns.
    let stream = unsafe { libc::fdopendir(copy) };
    if stream.is_null() {
        let e = std::io::Error::last_os_error();
        unsafe { libc::close(copy) };
        return Err(e).with_context(|| format!("listing {}", shown.display()));
    }
    let mut names = Vec::new();
    let read = loop {
        // readdir returns null at the end and on an error, and only errno
        // tells them apart.
        clear_errno();
        // SAFETY: `stream` is open, and the entry is read before the next call.
        let entry = unsafe { libc::readdir(stream) };
        if entry.is_null() {
            let e = std::io::Error::last_os_error();
            break if e.raw_os_error().unwrap_or(0) == 0 { Ok(()) } else { Err(e) };
        }
        // SAFETY: `d_name` is NUL-terminated.
        let name = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) };
        if name.to_bytes() != b"." && name.to_bytes() != b".." {
            names.push(name.to_owned());
        }
    };
    // SAFETY: `stream` is open, and closing it closes `copy`.
    unsafe { libc::closedir(stream) };
    read.with_context(|| format!("listing {}", shown.display()))?;
    Ok(names)
}

fn clear_errno() {
    // SAFETY: each returns this thread's errno.
    #[cfg(target_os = "macos")]
    unsafe {
        *libc::__error() = 0
    };
    #[cfg(not(target_os = "macos"))]
    unsafe {
        *libc::__errno_location() = 0
    };
}

pub(crate) fn remove_if_present(dir: &Path) -> Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("removing {}", dir.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Owner {
        // SAFETY: neither call takes arguments or can fail.
        Owner { uid: unsafe { libc::getuid() }, gid: unsafe { libc::getgid() } }
    }

    /// The walk reaches folders and single-name files. It passes over a file
    /// hard-linked in from outside, a link, the pruned folder, and a folder
    /// that is a link. The test collects what it would give away, since a
    /// test can't change an owner as root.
    #[test]
    fn a_tree_is_given_away_without_a_file_that_has_a_second_name() {
        let tmp = tempfile::tempdir().unwrap();
        let top = tmp.path().join("state");
        fs::create_dir_all(top.join("lake/deep")).unwrap();
        fs::create_dir_all(top.join("results")).unwrap();
        fs::write(top.join("lake/own"), "x").unwrap();
        fs::write(top.join("lake/deep/own"), "x").unwrap();
        fs::write(top.join("results/r"), "x").unwrap();
        fs::write(tmp.path().join("outside"), "x").unwrap();
        fs::hard_link(tmp.path().join("outside"), top.join("lake/linked")).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", top.join("lake/sym")).unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join("theirs"), "x").unwrap();
        std::os::unix::fs::symlink(&elsewhere, top.join("lake/linked-folder")).unwrap();

        let mut seen = Vec::new();
        let dir = open_dir(&top).unwrap();
        walk(&dir, &top, Some(&top.join("results")), &mut |_, path| {
            seen.push(path.strip_prefix(tmp.path()).unwrap().display().to_string());
            Ok(())
        })
        .unwrap();
        seen.sort();
        assert_eq!(seen, ["state", "state/lake", "state/lake/deep", "state/lake/deep/own", "state/lake/own"]);

        // To the account that owns it already, the whole walk changes nothing
        // and succeeds.
        give_tree(&top, Some(&top.join("results")), me()).unwrap();
        // The top itself as a link is refused.
        let link = tmp.path().join("state-link");
        std::os::unix::fs::symlink(&top, &link).unwrap();
        assert!(give_tree(&link, None, me()).unwrap_err().to_string().contains("is a link"));
        // A name that is gone is skipped, not an error.
        let gone = CString::new("gone").unwrap();
        assert!(stat_in(&dir, &gone, &top.join("gone")).unwrap().is_none());
        assert!(open_or_gone(&dir, &gone, libc::O_RDONLY, &top.join("gone")).unwrap().is_none());
    }

    #[test]
    fn files_are_written_only_when_they_change() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("com.virtues.test.plist");
        assert_eq!(read_private(&path).unwrap(), None);
        assert!(write_private(&path, "a", 0o644, Some(me())).unwrap());
        assert!(!write_private(&path, "a", 0o600, None).unwrap());
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600, "the mode is set when the body matches");
        assert!(write_private(&path, "b", 0o644, None).unwrap());
        assert_eq!(read_private(&path).unwrap().as_deref(), Some("b"));
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o644);
        let names: Vec<_> = fs::read_dir(tmp.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names.len(), 1, "no temp file left: {names:?}");
    }

    /// A link in place of a file is refused when reading and when writing,
    /// and what it points at is left as it was.
    #[test]
    fn a_link_in_place_of_a_file_is_never_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target");
        fs::write(&target, "keep").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
        let link = tmp.path().join("virtues.env");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert!(read_private(&link).unwrap_err().to_string().contains("is a link"));
        assert!(write_private(&link, "secret", 0o600, Some(me())).unwrap_err().to_string().contains("is a link"));
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o644);
        assert!(link.is_symlink());
    }

    /// A link in place of a folder, or as the folder a file is written in,
    /// is refused, and what it points at keeps its mode.
    /// A download into a folder another account owns: a link at the
    /// unfinished file's name is replaced, a link at the file's own name or
    /// in place of the folder is refused, and none is written through.
    #[test]
    fn a_download_is_never_written_through_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("sudoers");
        fs::write(&target, "keep").unwrap();
        let models = tmp.path().join("models");
        fs::create_dir(&models).unwrap();
        let dest = models.join("embed.gguf");

        // The unfinished file's name is a link out of the folder.
        std::os::unix::fs::symlink(&target, models.join("embed.part")).unwrap();
        let mut staged = Staged::begin(&dest).unwrap().expect("nothing is there yet");
        staged.file().write_all(b"model").unwrap();
        staged.install().unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "model");
        assert!(!dest.is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");

        // A real file with something in it is kept.
        assert!(Staged::begin(&dest).unwrap().is_none());

        // A folder at the file's name is refused before anything downloads.
        fs::create_dir(models.join("folder.gguf")).unwrap();
        assert!(Staged::begin(&models.join("folder.gguf")).err().unwrap().to_string().contains("is a folder"));

        // The file's own name is a link.
        fs::remove_file(&dest).unwrap();
        std::os::unix::fs::symlink(&target, &dest).unwrap();
        assert!(Staged::begin(&dest).err().unwrap().to_string().contains("is a link"));

        // The folder is a link.
        let elsewhere = tmp.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let linked = tmp.path().join("linked");
        std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
        assert!(Staged::begin(&linked.join("embed.gguf")).err().unwrap().to_string().contains("is a link"));
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");

        // A mismatched download leaves nothing behind.
        let other = models.join("other.gguf");
        let staged = Staged::begin(&other).unwrap().unwrap();
        staged.discard();
        assert!(!models.join("other.part").exists() && !other.exists());
    }

    /// The Linux state root may be a link, and nothing else may. The
    /// allowance is process-wide and set once, so this test owns it: no other
    /// test here uses the path it names.
    #[test]
    fn only_the_allowed_state_root_may_be_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let disk = tmp.path().join("disk");
        fs::create_dir(&disk).unwrap();
        let root = tmp.path().join("virtues");
        std::os::unix::fs::symlink(&disk, &root).unwrap();
        assert!(read_private(&root.join("virtues.env")).unwrap_err().to_string().contains("is a link"));

        allow_linked_root(&root);
        assert_eq!(read_private(&root.join("virtues.env")).unwrap(), None);
        assert!(write_private(&root.join("virtues.env"), "A=1\n", 0o600, None).unwrap());
        assert_eq!(fs::read_to_string(disk.join("virtues.env")).unwrap(), "A=1\n");
        refuse_link(&root).unwrap();
        // A link inside it is still refused.
        std::os::unix::fs::symlink(&disk, root.join("run")).unwrap();
        assert!(write_private(&root.join("run/x"), "x", 0o600, None).unwrap_err().to_string().contains("is a link"));
    }

    #[test]
    fn a_link_in_place_of_a_folder_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("elsewhere");
        fs::create_dir(&target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        let link = tmp.path().join("run");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert!(ensure_dir(&link, 0o700, me()).unwrap_err().to_string().contains("is a link"));
        assert!(write_private(&link.join("pg_hba.conf"), "x", 0o600, None).unwrap_err().to_string().contains("is a link"));
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);

        let real = tmp.path().join("data");
        ensure_dir(&real, 0o700, me()).unwrap();
        ensure_dir(&real, 0o711, me()).unwrap();
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o711);
    }

    #[test]
    fn commands_run_as_another_account_from_its_folder() {
        let cmd = as_user("virtues-postgres", Path::new("/var/lib/virtues-postgres"), &strings(&["initdb", "-D", "x"]));
        let std = cmd.as_std();
        let argv: Vec<String> =
            std::iter::once(std.get_program()).chain(std.get_args()).map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(argv, ["sudo", "-u", "virtues-postgres", "initdb", "-D", "x"]);
        assert_eq!(std.get_current_dir(), Some(Path::new("/var/lib/virtues-postgres")));
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
    }
}
