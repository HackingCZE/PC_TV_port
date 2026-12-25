//! Copies, moves and deletes files. Nothing here knows about the screen: `run`
//! and `delete` work through what they are given and report to two closures.
//!
//! The rules that keep the user's files safe:
//! - A copy is written under a temporary name in the target folder, flushed to
//!   the drive and only then gets its name. Until then nothing old is touched.
//! - The source of a move goes last, after the copy was compared by size, and
//!   only what was copied goes. A file added or changed meanwhile stays.
//! - Links are carried as links and never followed.
use rustix::fs::{AtFlags, CWD, Mode, OFlags, StatxAttributes, StatxFlags};
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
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
            // A folder can also be mounted in another one of the same drive.
            let flags = (AtFlags::SYMLINK_NOFOLLOW, StatxFlags::empty());
            let mount = rustix::fs::statx(CWD, &whole, flags.0, flags.1)
                .is_ok_and(|stat| stat.stx_attributes.contains(StatxAttributes::MOUNT_ROOT));
            drive |= mount || meta.dev() != around;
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

/// Whether two paths in one folder are one name on a drive that ignores case.
/// Some of its drivers give each spelling an inode number of its own, so `same`
/// cannot tell.
fn same_name(a: &Path, b: &Path) -> bool {
    shown(a).to_lowercase() == shown(b).to_lowercase()
}

/// Whether `path` is `folder` or anywhere in it, whatever links or mounts lead
/// there. A path that cannot be read counts, as the answer keeps files safe.
fn inside(path: &Path, folder: &Path) -> bool {
    match (path.canonicalize(), folder.canonicalize()) {
        (Ok(path), Ok(folder)) => path.ancestors().any(|above| same(above, &folder)),
        _ => true,
    }
}

/// Whether one of `leads`, the real paths that links lead to, is `to` or in it.
/// Replacing `to` would delete what they stand for and leave links to nothing.
fn holds_lead(to: &Path, leads: &[PathBuf]) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let Ok(to) = to.canonicalize() else {
        // A link to nothing.
        return false;
    };
    leads.iter().any(|lead| {
        // A link can spell the path in other letters, see `same_name`.
        lower(lead).starts_with(lower(&to)) || lead.ancestors().any(|above| same(above, &to))
    })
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
    use rustix::fs::{RenameFlags, renameat_with};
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

/// Gives `from` the name `to` and replaces what is there. The old file is there
/// whole until the new one takes its place. An old folder steps aside under a
/// name that can be seen, so that a power cut in between loses nothing.
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let old = match fs::symlink_metadata(to) {
        Err(error) if error.kind() == ErrorKind::NotFound => return rename_new(from, to),
        old => old?,
    };
    if !old.is_dir() && !fs::symlink_metadata(from)?.is_dir() {
        return fs::rename(from, to);
    }
    let aside = free(to)?;
    rename_new(to, &aside)?;
    if let Err(error) = rename_new(from, to) {
        rename_new(&aside, to)?;
        return Err(error);
    }
    sync_folder(to.parent().unwrap_or(to))?;
    // The new one is in place. What cannot be deleted of the old one stays.
    let _ = remove(&aside);
    Ok(())
}

/// Gives `from` its name in the target folder.
fn settle(from: &Path, to: &mut PathBuf, choice: Option<Choice>) -> io::Result<()> {
    if choice == Some(Choice::Replace) {
        return replace(from, to);
    }
    let wanted = to.clone();
    loop {
        match rename_new(from, to) {
            Err(error)
                if error.kind() == ErrorKind::AlreadyExists && choice == Some(Choice::Rename) =>
            {
                *to = free(&wanted)?;
            }
            result => return result,
        }
    }
}

/// The name of an unfinished copy. The dot hides it in Files.
fn part(id: u32) -> String {
    format!(".pctv-{id}.part")
}

/// Deletes an unfinished copy. Its folders can have the permissions of the
/// source already, which may forbid it.
fn discard(copy: &Path) -> io::Result<()> {
    for node in &scan(copy)?.nodes {
        if node.kind == Kind::Folder {
            let _ = fs::set_permissions(node.of(copy), Permissions::from_mode(0o700));
        }
    }
    remove(copy)
}

/// Deletes what a copy left in the folder when the power went out. What cannot
/// be deleted stays and is no reason not to copy.
fn sweep(target: &Path) -> io::Result<()> {
    for entry in fs::read_dir(target)? {
        let entry = entry?;
        let name = entry.file_name();
        let id = name.to_str().and_then(|name| {
            let id = name.strip_prefix(".pctv-")?.strip_suffix(".part")?;
            id.parse::<u32>().ok()
        });
        if let Some(id) = id
            && name.as_os_str() == OsStr::new(&part(id))
            && (id == std::process::id() || !Path::new(&format!("/proc/{id}")).exists())
        {
            let _ = discard(&entry.path());
        }
    }
    Ok(())
}

/// Tries the names and sizes in an item on the target drive. FAT has no "a:b" and
/// no 4 GB, and would say so only after hours of copying. The empty files for that
/// are in a folder that `sweep` knows, so they never meet or become one of the user.
fn check(item: &Path, tree: &Tree, target: &Path) -> Result<(), Fault> {
    let folder = target.join(part(std::process::id()));
    if DirBuilder::new().mode(0o700).create(&folder).is_err() {
        // The copy itself tells why, unless everything is skipped.
        return Ok(());
    }
    let refused = tree.nodes.iter().find_map(|node| {
        let from = node.of(item);
        let path = folder.join(from.file_name()?);
        // FAT takes a while to close a file that was open for writing.
        let flags = OFlags::CREATE | OFlags::EXCL | OFlags::RDONLY | OFlags::CLOEXEC;
        let file = rustix::fs::open(&path, flags, Mode::RUSR | Mode::WUSR);
        let fault = match file.map_err(io::Error::from) {
            Ok(file) => {
                // No drive goes to a place beyond its largest file.
                let end = File::from(file).seek(SeekFrom::Start(node.stamp.len));
                end.is_err().then(|| Fault::TooLarge(shown(&from)))
            }
            Err(error) => matches!(
                error.kind(),
                ErrorKind::InvalidInput | ErrorKind::InvalidFilename
            )
            .then(|| Fault::Failed(shown(&from))),
        };
        let _ = fs::remove_file(&path);
        fault
    });
    let _ = remove(&folder);
    refused.map_or(Ok(()), Err)
}

fn shown(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

struct Run<'a> {
    step: Step<'a>,
    done: u64,
    total: u64,
    name: String,
    buffer: Vec<u8>,
}

impl Run<'_> {
    fn advance(&mut self, bytes: u64) -> io::Result<()> {
        self.done += bytes;
        (self.step)(&Progress {
            done: self.done,
            total: self.total,
            name: &self.name,
        })
    }

    /// Copies one file onto the drive and returns the state it was copied in.
    fn file(&mut self, from: &Path, to: &Path) -> io::Result<Stamp> {
        // Neither a link nor a pipe that took the file's place is opened.
        let mut input = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(from)?;
        let before = input.metadata()?;
        if !before.is_file() {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(to)?;
        let (mut copied, mut waiting) = (0, 0);
        loop {
            let count = match input.read(&mut self.buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            output.write_all(&self.buffer[..count])?;
            copied += count as u64;
            waiting += count as u64;
            if waiting >= FLUSH {
                output.sync_data()?;
                waiting = 0;
            }
            self.advance(count as u64)?;
        }
        // FAT has no permissions and may refuse them and the time.
        let _ = output.set_permissions(Permissions::from_mode(before.mode() & 0o777));
        let _ = before.modified().and_then(|time| output.set_modified(time));
        output.sync_all()?;
        let state = stamp(&before);
        let whole = copied == before.len() && fs::symlink_metadata(to)?.len() == copied;
        if !whole || stamp(&fs::symlink_metadata(from)?) != state {
            // It was written to meanwhile, such as by a download.
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(state)
    }

    /// Copies an item to `to`, which must be free, and returns how many links
    /// and special files in it could not be.
    fn tree(&mut self, item: &Path, tree: &mut Tree, to: &Path) -> io::Result<usize> {
        let mut left = 0;
        for index in 0..tree.nodes.len() {
            let node = &mut tree.nodes[index];
            let (from, to) = (node.of(item), node.of(to));
            match node.kind {
                Kind::Folder => DirBuilder::new().mode(0o700).create(&to)?,
                Kind::File => node.stamp = self.file(&from, &to)?,
                Kind::Link => {
                    let link = fs::read_link(&from)?;
                    match std::os::unix::fs::symlink(link, &to) {
                        Ok(()) => {}
                        // FAT has no links.
                        Err(error)
                            if index > 0
                                && matches!(
                                    error.kind(),
                                    ErrorKind::PermissionDenied | ErrorKind::Unsupported
                                ) =>
                        {
                            left += 1;
                        }
                        Err(error) => return Err(error),
                    }
                }
                Kind::Special if index > 0 => left += 1,
                Kind::Special => return Err(ErrorKind::Unsupported.into()),
            }
            self.advance(0)?;
        }
        // A folder gets its permissions after what it holds, as they can forbid
        // to write in it.
        for node in tree
            .nodes
            .iter()
            .rev()
            .filter(|node| node.kind == Kind::Folder)
        {
            let (from, to) = (fs::symlink_metadata(node.of(item))?, node.of(to));
            let _ = fs::set_permissions(&to, Permissions::from_mode(from.mode() & 0o777));
            if from.mode() & 0o400 != 0 {
                sync_folder(&to)?;
            }
        }
        Ok(left)
    }

    /// Takes an item to `to`, which becomes the name it got, by a rename where a move stays on one drive.
    fn item(
        &mut self,
        item: &Path,
        tree: &mut Tree,
        to: &mut PathBuf,
        choice: Option<Choice>,
        moves: bool,
    ) -> Result<usize, Fault> {
        let name = self.name.clone();
        let target = to.parent().unwrap_or(to).to_owned();
        if moves {
            match settle(item, to, choice) {
                Err(error) if error.kind() == ErrorKind::CrossesDevices => {}
                result => {
                    result.map_err(|error| fault(&error, &name))?;
                    let _ = sync_folder(&target);
                    // Too late to cancel this one, so only the next step can.
                    self.done += tree.size();
                    return Ok(0);
                }
            }
        }
        let temporary = target.join(part(std::process::id()));
        let copied = self.tree(item, tree, &temporary).and_then(|left| {
            settle(&temporary, to, choice)?;
            sync_folder(&target)?;
            Ok(left)
        });
        let left = copied.map_err(|error| {
            // Of no use, and gone already if the drive is.
            let _ = discard(&temporary);
            fault(&error, &name)
        })?;
        if moves && (left > 0 || !delete_copied(item, tree, to)) {
            return Err(Fault::Kept(name));
        }
        Ok(left)
    }
}

impl Tree {
    fn size(&self) -> u64 {
        let files = self.nodes.iter().filter(|node| node.kind == Kind::File);
        files.map(|node| node.stamp.len).sum()
    }
}

/// Deletes the source of a move. First the whole copy is compared by size. Then
/// only what is still as it was copied goes, and a folder only once it is empty.
fn delete_copied(item: &Path, tree: &Tree, copy: &Path) -> bool {
    let complete = tree.nodes.iter().all(|node| {
        fs::symlink_metadata(node.of(copy)).is_ok_and(|meta| match node.kind {
            Kind::File => meta.is_file() && meta.len() == node.stamp.len,
            Kind::Folder => meta.is_dir(),
            Kind::Link => meta.is_symlink(),
            Kind::Special => false,
        })
    });
    let mut gone = complete;
    for node in tree.nodes.iter().rev().filter(|_| complete) {
        let path = node.of(item);
        let kept = || fs::symlink_metadata(&path).is_ok_and(|meta| stamp(&meta) == node.stamp);
        gone &= match node.kind {
            Kind::Folder => fs::remove_dir(&path).is_ok(),
            _ => kept() && fs::remove_file(&path).is_ok(),
        };
    }
    gone
}

/// Copies or moves the items into the folder `target`. The first thing that
/// goes wrong ends it: what is done stays done and everything else is as before.
/// `fixed` are folders that are neither moved nor replaced.
pub fn run(
    items: &[PathBuf],
    target: &Path,
    moves: bool,
    fixed: &[PathBuf],
    ask: Ask,
    step: Step,
) -> Result<Done, Fault> {
    let failed = |error: io::Error| fault(&error, &shown(target));
    let target = &target.canonicalize().map_err(failed)?;
    sweep(target).map_err(failed)?;
    // Everything is read and checked before the first file is touched.
    let mut trees = Vec::new();
    let mut leads = Vec::new();
    let device = |path: &Path| fs::symlink_metadata(path).ok().map(|meta| meta.dev());
    for item in items {
        let name = shown(item);
        let tree = scan(item).map_err(|error| fault(&error, &name))?;
        if tree.nodes[0].kind == Kind::Folder && inside(target, item) {
            return Err(Fault::Itself);
        }
        if item.file_name().is_none() || moves && (tree.drive || holds_fixed(item, fixed)) {
            return Err(Fault::Fixed(name));
        }
        if device(item) != device(target) {
            check(item, &tree, target)?;
        }
        let links = tree.nodes.iter().filter(|node| node.kind == Kind::Link);
        leads.extend(links.filter_map(|link| link.of(item).canonicalize().ok()));
        trees.push(tree);
    }
    let mut run = Run {
        step,
        done: 0,
        total: trees.iter().map(Tree::size).sum(),
        name: String::new(),
        buffer: vec![0; PART],
    };
    let mut done = Done::default();
    let mut always = None;
    let mut placed: Vec<PathBuf> = Vec::new();
    for (index, (item, tree)) in items.iter().zip(&mut trees).enumerate() {
        run.name = shown(item);
        let name = run.name.clone();
        run.advance(0).map_err(|error| fault(&error, &name))?;
        let mut to = target.join(item.file_name().unwrap_or_default());
        let mut choice = None;
        if exists(&to).map_err(|error| fault(&error, &name))? {
            let old = fs::symlink_metadata(&to).map_err(|error| fault(&error, &name))?;
            choice = Some(if same(item, &to) {
                // Its own folder. A copy gets another name there and a move
                // has nothing to do.
                if moves { Choice::Skip } else { Choice::Rename }
            } else {
                // Not the item itself, which can be a link to anywhere.
                let around = item.parent().unwrap_or(item);
                let one_drive = || scan(&to).is_ok_and(|tree| !tree.drive);
                // FAT takes "A" and "a" for one name. The first must not go for
                // the second.
                let brought = |placed: &PathBuf| same(placed, &to) || same_name(placed, &to);
                let replaceable = !placed.iter().any(brought)
                    && !holds_lead(&to, &leads)
                    && (!old.is_dir()
                        || !inside(around, &to) && !holds_fixed(&to, fixed) && one_drive());
                match always {
                    Some(Choice::Replace) if !replaceable => None,
                    always => always,
                }
                .or_else(|| {
                    let clash = Clash {
                        name: &name,
                        folder: old.is_dir(),
                        replaceable,
                        more: index + 1 < items.len(),
                    };
                    let (choice, all) = ask(&clash)?;
                    always = all.then_some(choice).or(always);
                    Some(choice)
                })
                .filter(|choice| *choice != Choice::Replace || replaceable)
                .ok_or(Fault::Cancelled)?
            });
        }
        if choice == Some(Choice::Skip) {
            done.skipped += 1;
            run.total -= tree.size();
            continue;
        }
        done.left += run.item(item, tree, &mut to, choice, moves)?;
        if moves {
            // Or a drive pulled out now keeps the old name beside the new one.
            // On FAT both lead to the same data, and deleting one breaks both.
            let _ = sync_folder(item.parent().unwrap_or(item));
        }
        placed.push(to);
        done.items += 1;
    }
    Ok(done)
}

/// Deletes the items for good. A link goes itself and not what it leads to.
pub fn delete(items: &[PathBuf], fixed: &[PathBuf], step: Step) -> Result<usize, Fault> {
    for item in items {
        let tree = scan(item).map_err(|error| fault(&error, &shown(item)))?;
        if tree.drive || item.file_name().is_none() || holds_fixed(item, fixed) {
            return Err(Fault::Fixed(shown(item)));
        }
    }
    for (index, item) in items.iter().enumerate() {
        let name = shown(item);
        let progress = Progress {
            done: index as u64,
            total: items.len() as u64,
            name: &name,
        };
        step(&progress)
            .and_then(|()| remove(item))
            .map_err(|error| fault(&error, &name))?;
    }
    Ok(items.len())
}

#[cfg(test)]
mod tests;
