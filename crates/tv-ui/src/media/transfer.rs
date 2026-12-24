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
