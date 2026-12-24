//! Copies, moves and deletes files. Nothing here knows about the screen: `run`
//! and `delete` work through what they are given and report to two closures.
//!
//! The rules that keep the user's files safe:
//! - A copy is written under a temporary name in the target folder, flushed to
//!   the drive and only then gets its name. Until then nothing old is touched.
//! - The source of a move goes last, after the copy was compared by size, and
//!   only what was copied goes. A file added or changed meanwhile stays.
//! - Links are carried as links and never followed.
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const PART: usize = 1024 * 1024;
/// A USB drive takes minutes to write what the memory took in a second. Waiting
/// for it this often keeps the progress and Cancel true.
const FLUSH: u64 = 16 * 1024 * 1024;

pub struct Progress<'a> {
    pub done: u64,
    pub total: u64,
    pub name: &'a str,
}

/// Called for every part of a file. An error ends the run as a failed write
/// would, `ErrorKind::Interrupted` as a cancelled one.
pub type Step<'a> = &'a mut dyn FnMut(&Progress) -> io::Result<()>;

/// The target folder already has something of this name.
pub struct Clash<'a> {
    pub name: &'a str,
    /// What is there is a folder, so replacing it deletes everything in it.
    pub folder: bool,
    /// Whether it may be replaced at all.
    pub replaceable: bool,
    /// Whether other items follow, which the same answer could serve.
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Skip,
    Rename,
    Replace,
}

/// Answers a clash, and whether the answer holds for all others. `None` cancels.
pub type Ask<'a> = &'a mut dyn FnMut(&Clash) -> Option<(Choice, bool)>;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub items: usize,
    pub skipped: usize,
    /// Links and special files in a folder that the target drive cannot hold.
    pub left: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    Cancelled,
    /// A folder would be copied into itself.
    Itself,
    /// A drive or one of the folders PC TV needs, which stay where they are.
    Fixed(String),
    Full(String),
    TooLarge(String),
    /// The drive does not answer or is gone.
    Gone(String),
    /// The copy is complete, but the original or a part of it is still there.
    Kept(String),
    Failed(String),
}

fn fault(error: &io::Error, name: &str) -> Fault {
    let name = name.to_owned();
    match error.kind() {
        ErrorKind::Interrupted => Fault::Cancelled,
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Fault::Full(name),
        ErrorKind::FileTooLarge => Fault::TooLarge(name),
        // An unplugged drive is unmounted, so its folders are not found.
        ErrorKind::NotFound => Fault::Gone(name),
        _ => match error.raw_os_error() {
            Some(libc::EIO | libc::ENXIO | libc::ENODEV | libc::ENOTCONN) => Fault::Gone(name),
            _ => Fault::Failed(name),
        },
    }
}

/// What tells one state of a file from another. Its inode number does not: FAT
/// gives a file another one whenever the kernel reads it anew.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: (i64, i64),
}

fn stamp(meta: &Metadata) -> Stamp {
    Stamp {
        len: meta.len(),
        modified: (meta.mtime(), meta.mtime_nsec()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Folder,
    File,
    Link,
    Special,
}

struct Node {
    /// Relative to the item, empty for the item itself.
    path: PathBuf,
    kind: Kind,
    stamp: Stamp,
}

impl Node {
    fn of(&self, root: &Path) -> PathBuf {
        // Joining an empty path would add a slash, which follows a link.
        if self.path.as_os_str().is_empty() {
            root.to_owned()
        } else {
            root.join(&self.path)
        }
    }
}

/// An item with everything in it, each folder before what it holds. What comes
/// into a folder later is not in the list, so it is neither copied nor deleted.
struct Tree {
    nodes: Vec<Node>,
    /// Another drive is mounted in it.
    drive: bool,
}

fn scan(item: &Path) -> io::Result<Tree> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut waiting = vec![PathBuf::new()];
    let mut drive = false;
    let device = fs::symlink_metadata(item)?.dev();
    while let Some(path) = waiting.pop() {
        let mut node = Node {
            path,
            kind: Kind::Special,
            stamp: Stamp {
                len: 0,
                modified: (0, 0),
            },
        };
        let whole = node.of(item);
        let meta = fs::symlink_metadata(&whole)?;
        node.stamp = stamp(&meta);
        if meta.is_dir() {
            node.kind = Kind::Folder;
            for entry in fs::read_dir(&whole)? {
                waiting.push(node.path.join(entry?.file_name()));
            }
        } else if meta.is_symlink() {
            node.kind = Kind::Link;
        } else if meta.is_file() {
            node.kind = Kind::File;
        }
        // The item itself is one when its parent is on another drive.
        if meta.is_dir() {
            let root = nodes.is_empty();
            let around = if root {
                fs::metadata(item.join(".."))?.dev()
            } else {
                device
            };
            drive |= meta.dev() != around;
        }
        nodes.push(node);
    }
    Ok(Tree { nodes, drive })
}

/// Whether two paths lead to the same file, link or folder.
fn same(a: &Path, b: &Path) -> bool {
    let id = |path: &Path| {
        let meta = fs::symlink_metadata(path).ok()?;
        Some((meta.dev(), meta.ino()))
    };
    a == b || id(a).is_some_and(|a| id(b) == Some(a))
}

/// Whether `path` is `folder` or anywhere in it, whatever links or mounts lead
/// there. A path that cannot be read counts, as the answer keeps files safe.
fn inside(path: &Path, folder: &Path) -> bool {
    match (path.canonicalize(), folder.canonicalize()) {
        (Ok(path), Ok(folder)) => path.ancestors().any(|above| same(above, &folder)),
        _ => true,
    }
}

/// Whether one of the folders that have to stay is `item` or in it.
fn holds_fixed(item: &Path, fixed: &[PathBuf]) -> bool {
    fixed.iter().any(|path| path.exists() && inside(path, item))
}

fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// The first of "name (2)", "name (3)" and so on that is free.
fn free(path: &Path) -> io::Result<PathBuf> {
    // The dots in the name of a folder are not an extension.
    let folder = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
    let whole = path.file_name().unwrap_or_default();
    let (stem, extension) = match path.extension() {
        Some(extension) if !folder => (path.file_stem().unwrap_or_default(), Some(extension)),
        _ => (whole, None),
    };
    let mut number = 2;
    loop {
        let mut name = OsString::from(stem);
        name.push(format!(" ({number})"));
        if let Some(extension) = extension {
            name.push(".");
            name.push(extension);
        }
        let next = path.with_file_name(name);
        if !exists(&next)? {
            return Ok(next);
        }
        number += 1;
    }
}

/// Renames without ever replacing what has the name `to`.
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    let result = renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE);
    match result.map_err(io::Error::from) {
        // A file system without that flag. PC TV is the only one writing here,
        // so looking first is enough.
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::InvalidInput | ErrorKind::Unsupported
            ) =>
        {
            if exists(to)? {
                return Err(ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        result => result,
    }
}

/// Writes the names in a folder to the drive. Some file systems cannot, which
/// is no reason to fail.
fn sync_folder(folder: &Path) -> io::Result<()> {
    match File::open(folder)?.sync_all() {
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::InvalidInput | ErrorKind::Unsupported
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

fn remove(path: &Path) -> io::Result<()> {
    // `remove_dir_all` deletes the links in a folder and not what they lead to.
    let result = if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
