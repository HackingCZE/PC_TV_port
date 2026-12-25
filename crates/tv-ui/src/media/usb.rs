//! USB drives and the partitions of the computer's own disks. udisks2 mounts a
//! USB drive as it is plugged in, under /media, and lets go of it for Eject.
//! image/system.sh allows both to the TV user. A partition is opened when it is
//! chosen, read only and by image/open-partition.sh. It has a list of its own, so
//! that Eject, which turns a drive off, never meets one.
use crate::{MenuWindow, Page, Ui, i18n::t};
use serde::Deserialize;
use slint::ComponentHandle;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Mutex,
    atomic::{AtomicU32, Ordering},
};
use std::{thread, time::Duration};

/// A file system on a USB drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    device: String,
    /// The whole drive that it is on.
    disk: String,
    /// Empty without a label.
    pub name: String,
    pub mount: Option<PathBuf>,
}

/// A partition of the computer's own disks, such as the one of Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    /// Such as sda3.
    id: String,
    pub name: String,
    pub size: String,
    /// The folder to show first.
    pub start: PathBuf,
    open: bool,
}

/// Where the partitions are opened. Nothing in it can be changed.
pub const PARTITIONS: &str = "/run/pctv";

impl Partition {
    pub fn root(&self) -> PathBuf {
        Path::new(PARTITIONS).join(&self.id)
    }
}

static VOLUMES: Mutex<Vec<Volume>> = Mutex::new(Vec::new());
static OWN: Mutex<Vec<Partition>> = Mutex::new(Vec::new());
/// Counts the changes of `VOLUMES` and `OWN`, for a list that is open.
static CHANGES: AtomicU32 = AtomicU32::new(0);

#[derive(Deserialize)]
struct Devices {
    blockdevices: Vec<Device>,
}

/// One entry of `lsblk --json`, with its partitions.
#[derive(Deserialize)]
struct Device {
    path: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    size: Option<String>,
    label: Option<String>,
    fstype: Option<String>,
    tran: Option<String>,
    parttype: Option<String>,
    #[serde(default)]
    mountpoints: Vec<Option<String>>,
    #[serde(default)]
    children: Vec<Device>,
}

impl Device {
    /// Where it and everything in it is mounted, also through encryption or LVM.
    fn mounts(&self) -> Vec<&str> {
        let own = self.mountpoints.iter().flatten().map(String::as_str);
        own.chain(self.children.iter().flat_map(Device::mounts))
            .collect()
    }
}

/// The partition a computer starts from. There is nothing to see in it.
const EFI: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";

fn volumes(json: &str) -> Vec<Volume> {
    let Ok(devices) = serde_json::from_str::<Devices>(json) else {
        return Vec::new();
    };
    let ours = |mount: &str| mount.starts_with("/media/") || mount.starts_with("/run/media/");
    let mut found = Vec::new();
    for disk in &devices.blockdevices {
        // PC TV itself can run from a USB drive. That one is left alone.
        if disk.tran.as_deref() != Some("usb") || !disk.mounts().into_iter().all(ours) {
            continue;
        }
        // A drive without partitions holds the files itself.
        let whole = std::slice::from_ref(disk);
        let parts = if disk.children.is_empty() {
            whole
        } else {
            &disk.children
        };
        for part in parts {
            let files = part.fstype.as_deref().is_some_and(|kind| {
                !matches!(
                    kind,
                    "swap" | "crypto_LUKS" | "LVM2_member" | "linux_raid_member"
                )
            });
            if files && part.parttype.as_deref() != Some(EFI) {
                found.push(Volume {
                    device: part.path.clone(),
                    disk: disk.path.clone(),
                    name: part.label.clone().unwrap_or_default(),
                    mount: part.mounts().first().map(PathBuf::from),
                });
            }
        }
    }
    found
}

/// Partitions that only serve a system: EFI, reserved by Microsoft, Windows
/// recovery, swap and the root of Linux, then EFI and Windows recovery on a disk
/// with an MBR. image/open-partition.sh has the same rules.
const SYSTEM: [&str; 7] = [
    EFI,
    "e3c9e316-0b5c-4db8-817d-f92df00215ae",
    "de94bba4-06d1-4d40-a16a-bfd50179d6ac",
    "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f",
    "4f68bce3-e8cd-4db1-96e7-fbcaf984b709",
    "0xef",
    "0x27",
];

/// The partitions with files on the computer's own disks. Those that PC TV uses
/// are mounted elsewhere than in `folder`. Locked ones are left out, see #67.
pub(super) fn partitions(json: &str, folder: &Path) -> Vec<Partition> {
    let Ok(devices) = serde_json::from_str::<Devices>(json) else {
        return Vec::new();
    };
    let mut disks = devices.blockdevices;
    disks.retain(|disk| disk.tran.as_deref() != Some("usb"));
    let mut found = Vec::new();
    for part in disks.iter().flat_map(|disk| &disk.children) {
        let id = part.path.trim_start_matches("/dev/");
        let root = folder.join(id);
        let mounts = part.mounts();
        let files = part.fstype.as_deref().filter(|kind| {
            let known = ["ntfs", "exfat", "vfat", "ext2", "ext3", "ext4", "btrfs"];
            known.contains(kind)
        });
        let system = |kind| SYSTEM.contains(&kind);
        let Some(files) = files else { continue };
        if part.kind.as_deref() != Some("part")
            || part.parttype.as_deref().is_some_and(system)
            || mounts.iter().any(|mount| Path::new(mount) != root)
        {
            continue;
        }
        // Only an open one shows whether it has Windows on it.
        let windows = root.join("Windows/System32").is_dir();
        let users = root.join("Users");
        found.push(Partition {
            id: id.to_owned(),
            name: match &part.label {
                Some(label) => label.clone(),
                None if windows => "Windows".into(),
                None => files.trim_start_matches('v').to_uppercase(),
            },
            // "540G" becomes "540 GB".
            size: part.size.as_deref().map_or_else(String::new, |size| {
                let number = size.trim_end_matches(char::is_alphabetic);
                format!("{number} {}B", &size[number.len()..])
            }),
            start: if windows && users.is_dir() {
                users
            } else {
                root
            },
            open: !mounts.is_empty(),
        });
    }
    let all = found.clone();
    for part in &mut found {
        let twin = |other: &&Partition| (&other.name, &other.size) == (&part.name, &part.size);
        if all.iter().filter(twin).count() > 1 {
            part.size += &format!(" · {}", part.id);
        }
    }
    found
}

/// Whether anything on the drive is mounted, also what is not in `volumes`. It
/// counts as mounted if that cannot be told.
fn in_use(json: &str, disk: &str) -> bool {
    let Ok(devices) = serde_json::from_str::<Devices>(json) else {
        return true;
    };
    let mut disks = devices.blockdevices.iter();
    disks.any(|device| device.path == disk && !device.mounts().is_empty())
}

/// NAME is not read. Without it lsblk lists partitions beside their drive
/// instead of in it.
fn lsblk() -> String {
    let columns = "NAME,PATH,TYPE,SIZE,LABEL,FSTYPE,TRAN,PARTTYPE,MOUNTPOINTS";
    let output = Command::new("lsblk")
        .args(["--json", "-o", columns])
        .output();
    output.map_or_else(
        |_| String::new(),
        |output| String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

fn read() -> Vec<Volume> {
    volumes(&lsblk())
}

fn publish(json: &str) {
    fn update<T: PartialEq>(shown: &Mutex<T>, now: T) {
        let mut shown = shown.lock().unwrap();
        if *shown != now {
            *shown = now;
            CHANGES.fetch_add(1, Ordering::Relaxed);
        }
    }
    update(&VOLUMES, volumes(json));
    update(&OWN, partitions(json, Path::new(PARTITIONS)));
}

pub fn changes() -> u32 {
    CHANGES.load(Ordering::Relaxed)
}

/// The mounted drives with their names and folders.
pub fn mounted() -> Vec<(String, PathBuf)> {
    let volumes = VOLUMES.lock().unwrap();
    let mounted = volumes.iter().filter_map(|volume| {
        let name = if volume.name.is_empty() {
            t("usb")
        } else {
            &volume.name
        };
        Some((name.to_owned(), volume.mount.clone()?))
    });
    mounted.collect()
}

/// The partitions of the computer's own disks.
pub fn own() -> Vec<Partition> {
    let mut own = OWN.lock().unwrap().clone();
    for part in &mut own {
        part.size = part.size.replace('.', t("decimal"));
    }
    own
}

/// Whether a folder is on one of them, where nothing can be changed.
pub fn read_only(folder: &Path) -> bool {
    folder.starts_with(PARTITIONS)
}

/// Opens the partition that `folder` is on, unless it is open, and returns the
/// folder to show. Any other folder is returned as it is. An error is the id of
/// its text.
pub fn open(folder: &Path) -> Result<PathBuf, &'static str> {
    static TURN: Mutex<()> = Mutex::new(());
    if !read_only(folder) {
        return Ok(folder.to_owned());
    }
    // Choosing it twice waits for the first.
    let _turn = TURN.lock().unwrap();
    let find = || {
        let mut own = own().into_iter();
        own.find(|part| folder.starts_with(part.root()))
    };
    match find() {
        Some(part) if !part.open => mount(&part.id)?,
        _ => return Ok(folder.to_owned()),
    }
    publish(&lsblk());
    let opened = find().filter(|part| part.open);
    opened.map(|part| part.start).ok_or("partition.failed")
}

#[cfg(test)]
pub fn pretend(id: &str) {
    *OWN.lock().unwrap() = vec![Partition {
        id: id.into(),
        name: "NTFS".into(),
        size: "540 GB".into(),
        start: Path::new(PARTITIONS).join(id),
        open: false,
    }];
}

fn mount(id: &str) -> Result<(), &'static str> {
    const HELPER: &str = "/opt/pctv/open-partition.sh";
    if !Path::new(HELPER).is_file() {
        return Err("partition.old");
    }
    let sudo = Command::new("sudo")
        .args(["-n", HELPER, id])
        .stdin(Stdio::null())
        .spawn();
    let failed = |error| {
        eprintln!("open-partition.sh: {error}");
        "partition.failed"
    };
    let mut sudo = sudo.map_err(failed)?;
    // A disk that does not answer would keep it for good, and it belongs to
    // root, so it cannot be stopped from here.
    for _ in 0..300 {
        if let Some(status) = sudo.try_wait().map_err(failed)? {
            return match status.code() {
                Some(0) => Ok(()),
                // sudo itself, as its rule for the helper is missing.
                Some(1) => Err("partition.old"),
                _ => Err("partition.failed"),
            };
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("partition.slow")
}

fn udisks(verb: &str, device: &str) -> bool {
    let output = Command::new("udisksctl")
        .args([verb, "--no-user-interaction", "-b", device])
        .output();
    match output {
        Ok(output) if output.status.success() => true,
        Ok(output) => {
            eprint!("udisksctl: {}", String::from_utf8_lossy(&output.stderr));
            false
        }
        Err(error) => {
            eprintln!("udisksctl: {error}");
            false
        }
    }
}

/// Shows a message, unless it would cover a page or a film.
fn tell(window: &slint::Weak<MenuWindow>, id: &'static str, name: String) -> bool {
    let shown = window.upgrade_in_event_loop(move |window| {
        let page = window.global::<Ui>().get_page();
        if !matches!(page, Page::Browser | Page::Video | Page::Photos) {
            let name = if name.is_empty() { t("usb") } else { &name };
            window.set_message(t(id).replace("{name}", name).into());
        }
    });
    shown.is_ok()
}

/// Mounts what is new and returns whether that worked, with the names. udisks
/// can be later than lsblk to know a drive, so only the last look gives up.
fn mount_new(
    found: Vec<Volume>,
    last: bool,
    tried: &mut BTreeSet<String>,
    mount: impl Fn(&str) -> bool,
) -> Vec<(bool, String)> {
    let mut news = Vec::new();
    for volume in found {
        if volume.mount.is_some() {
            tried.insert(volume.device);
        } else if !tried.contains(&volume.device) {
            let mounted = mount(&volume.device);
            if mounted || last {
                tried.insert(volume.device);
                news.push((mounted, volume.name));
            }
        }
    }
    news
}

/// Mounts what is plugged in. Every two seconds it only lists a folder of the
/// kernel, and asks for more once that list has changed.
pub fn watch(window: &MenuWindow) {
    let weak = window.as_weak();
    thread::spawn(move || {
        let mut blocks: Option<BTreeSet<String>> = None;
        // What cannot be mounted, or was ejected, is not tried again until it
        // is plugged in anew.
        let mut tried = BTreeSet::new();
        let mut looks = 0;
        let mut first = true;
        loop {
            let entries = std::fs::read_dir("/sys/class/block").into_iter();
            let now: BTreeSet<_> = entries
                .flatten()
                .flatten()
                .map(|entry| format!("/dev/{}", entry.file_name().to_string_lossy()))
                .collect();
            if blocks.as_ref() != Some(&now) {
                tried.retain(|device| now.contains(device));
                first = blocks.is_none();
                blocks = Some(now);
                // udev reads the label and the kind a moment after the drive
                // shows up.
                looks = 5;
            }
            if looks > 0 {
                looks -= 1;
                let mount = |device: &str| udisks("mount", device);
                for (mounted, name) in mount_new(read(), looks == 0, &mut tried, mount) {
                    let id = if mounted { "usb.ready" } else { "usb.failed" };
                    // Nothing is new about a drive that was there at the start.
                    if !(first && mounted) && !tell(&weak, id, name) {
                        return;
                    }
                }
                publish(&lsblk());
            }
            thread::sleep(Duration::from_secs(2));
        }
    });
}

/// The drive that a folder is on, by its place in `volumes`.
fn holder<'a>(volumes: &'a [Volume], folder: &Path) -> Option<&'a Volume> {
    volumes.iter().find(|volume| {
        let mount = volume.mount.as_deref();
        mount.is_some_and(|mount| folder.starts_with(mount))
    })
}

/// The folder where the drive that holds `folder` is mounted.
pub fn root(folder: &Path) -> Option<PathBuf> {
    holder(&VOLUMES.lock().unwrap(), folder)?.mount.clone()
}

/// Unmounts everything on the drive that holds `folder` and turns it off. An
/// unmount ends only after all of it is written.
pub fn eject(window: &MenuWindow, folder: &Path) {
    let volumes = VOLUMES.lock().unwrap().clone();
    let Some(disk) = holder(&volumes, folder).map(|volume| volume.disk.clone()) else {
        return;
    };
    window.set_message(t("usb.ejecting").into());
    let weak = window.as_weak();
    thread::spawn(move || {
        let mut parts = volumes
            .iter()
            .filter(|volume| volume.disk == disk && volume.mount.is_some());
        let unmounted = parts.all(|volume| {
            // A preview may still be reading from it.
            (0..6).any(|turn| {
                thread::sleep(Duration::from_millis(500 * turn.min(1)));
                udisks("unmount", &volume.device)
            })
        });
        // Some drives cannot be turned off. Unmounted it is safe anyway, but it
        // also stays on if a part that was not known of is still mounted.
        let free = unmounted && (udisks("power-off", &disk) || !in_use(&lsblk(), &disk));
        publish(&lsblk());
        let id = if free { "usb.ejected" } else { "usb.busy" };
        tell(&weak, id, String::new());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_from_lsblk() {
        let json = r#"{"blockdevices": [
            {"path": "/dev/sda", "label": null, "fstype": null, "tran": "sata", "parttype": null,
             "mountpoints": [null], "children": [
                {"path": "/dev/sda1", "label": "root", "fstype": "ext4", "tran": null,
                 "parttype": null, "mountpoints": ["/"]}]},
            {"path": "/dev/sdb", "label": null, "fstype": null, "tran": "usb", "parttype": null,
             "mountpoints": [null], "children": [
                {"path": "/dev/sdb1", "label": "EFI", "fstype": "vfat", "tran": null,
                 "parttype": "c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "mountpoints": [null]},
                {"path": "/dev/sdb2", "label": "Filmy", "fstype": "exfat", "tran": null,
                 "parttype": null, "mountpoints": ["/media/tv/Filmy"]},
                {"path": "/dev/sdb3", "label": null, "fstype": "swap", "tran": null,
                 "parttype": null, "mountpoints": [null]}]},
            {"path": "/dev/sdc", "label": null, "fstype": "vfat", "tran": "usb", "parttype": null,
             "mountpoints": [null]},
            {"path": "/dev/sdd", "label": null, "fstype": null, "tran": "usb", "parttype": null,
             "mountpoints": [null], "children": [
                {"path": "/dev/sdd1", "label": "data", "fstype": "ext4", "tran": null,
                 "parttype": null, "mountpoints": [null]},
                {"path": "/dev/sdd2", "label": null, "fstype": "crypto_LUKS", "tran": null,
                 "parttype": null, "mountpoints": [null], "children": [
                    {"path": "/dev/mapper/root", "label": null, "fstype": "ext4", "tran": null,
                     "parttype": null, "mountpoints": ["/"]}]}]}]}"#;
        let found = volumes(json);
        let volume = |device: &str, disk: &str, name: &str, mount: Option<&str>| Volume {
            device: device.into(),
            disk: disk.into(),
            name: name.into(),
            mount: mount.map(PathBuf::from),
        };
        let films = volume("/dev/sdb2", "/dev/sdb", "Filmy", Some("/media/tv/Filmy"));
        assert_eq!(found, [films, volume("/dev/sdc", "/dev/sdc", "", None)]);
        assert_eq!(volumes("lsblk: failed"), []);
        // The last one is mounted, though only through its encryption.
        let used = ["/dev/sdb", "/dev/sdc", "/dev/sdd"].map(|disk| in_use(json, disk));
        assert_eq!(used, [true, false, true]);
        assert!(in_use("lsblk: failed", "/dev/sdc"));

        let at = |folder: &str| holder(&found, Path::new(folder)).map(|volume| &*volume.device);
        assert_eq!(at("/media/tv/Filmy/2024"), Some("/dev/sdb2"));
        assert_eq!(at("/media/tv/Filmy 2"), None);
        assert_eq!(at("/home/tv"), None);
    }

    #[test]
    fn a_drive_that_udisks_does_not_know_yet_is_tried_again() {
        let volume = |device: &str, mount: Option<&str>| Volume {
            device: device.into(),
            disk: device.into(),
            name: device.into(),
            mount: mount.map(PathBuf::from),
        };
        let mut tried = BTreeSet::new();
        // sdb is known from the third look on, sdc never, and sdd was mounted
        // by something else and is ejected later.
        let mut look = |number: u32| {
            let sdd = (number == 1).then_some("/media/tv/sdd");
            let found = vec![volume("sdb", None), volume("sdc", None), volume("sdd", sdd)];
            mount_new(found, number == 5, &mut tried, |device| {
                assert_ne!(device, "sdd");
                device == "sdb" && number >= 3
            })
        };
        assert_eq!([look(1), look(2)], [vec![], vec![]]);
        assert_eq!(look(3), [(true, "sdb".into())]);
        assert_eq!(look(4), []);
        assert_eq!(look(5), [(false, "sdc".into())]);
        assert_eq!(look(5), []);
    }

    /// What lsblk 2.41.5 printed on Debian 13, without the swap partition.
    #[test]
    fn a_real_drive_with_two_partitions() {
        let json = r#"{"blockdevices": [
            {"name": "sda", "path": "/dev/sda", "label": null, "fstype": null, "tran": "sata",
             "parttype": null, "mountpoints": [], "children": [
                {"name": "sda1", "path": "/dev/sda1", "label": null, "fstype": "vfat", "tran": null,
                 "parttype": "c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "mountpoints": ["/boot/efi"]},
                {"name": "sda2", "path": "/dev/sda2", "label": null, "fstype": "ext4", "tran": null,
                 "parttype": "0fc63daf-8483-4772-8e79-3d69d8477de4", "mountpoints": ["/"]}]},
            {"name": "sdb", "path": "/dev/sdb", "label": null, "fstype": null, "tran": "usb",
             "parttype": null, "mountpoints": [], "children": [
                {"name": "sdb1", "path": "/dev/sdb1", "label": "FILMY", "fstype": "exfat", "tran": null,
                 "parttype": "0fc63daf-8483-4772-8e79-3d69d8477de4", "mountpoints": ["/media/tv/FILMY"]},
                {"name": "sdb2", "path": "/dev/sdb2", "label": "FOTKY", "fstype": "vfat", "tran": null,
                 "parttype": "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7", "mountpoints": ["/media/tv/FOTKY"]}]},
            {"name": "sr0", "path": "/dev/sr0", "label": null, "fstype": null, "tran": "sata",
             "parttype": null, "mountpoints": []}]}"#;
        let found = volumes(json);
        let found: Vec<_> = found.iter().map(|v| (&*v.disk, &*v.name)).collect();
        assert_eq!(found, [("/dev/sdb", "FILMY"), ("/dev/sdb", "FOTKY")]);
        assert!(in_use(json, "/dev/sdb"));
    }

    /// The disk of a laptop with Windows, as lsblk 2.41.5 describes it, without
    /// the values that are not read. After it a second one, an old one with an MBR
    /// and half a RAID, and a USB drive.
    const LAPTOP: &str = r#"{"blockdevices": [
        {"path": "/dev/sda", "type": "disk", "size": "931.5G", "tran": "sata", "mountpoints": [], "children": [
            {"path": "/dev/sda1", "type": "part", "size": "100M", "fstype": "vfat", "parttype": "c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "mountpoints": []},
            {"path": "/dev/sda2", "type": "part", "size": "16M", "parttype": "e3c9e316-0b5c-4db8-817d-f92df00215ae", "mountpoints": []},
            {"path": "/dev/sda3", "type": "part", "size": "540G", "fstype": "ntfs", "parttype": "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7", "mountpoints": []},
            {"path": "/dev/sda4", "type": "part", "size": "547M", "fstype": "ntfs", "parttype": "de94bba4-06d1-4d40-a16a-bfd50179d6ac", "mountpoints": []},
            {"path": "/dev/sda5", "type": "part", "size": "976M", "fstype": "vfat", "parttype": "c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "mountpoints": ["/boot/efi"]},
            {"path": "/dev/sda6", "type": "part", "size": "380.3G", "fstype": "ext4", "parttype": "0fc63daf-8483-4772-8e79-3d69d8477de4", "mountpoints": ["/"]},
            {"path": "/dev/sda7", "type": "part", "size": "9.6G", "fstype": "swap", "parttype": "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f", "mountpoints": ["[SWAP]"]}]},
        {"path": "/dev/nvme0n1", "type": "disk", "size": "1.8T", "tran": "nvme", "mountpoints": [], "children": [
            {"path": "/dev/nvme0n1p1", "type": "part", "size": "1.5T", "label": "Data", "fstype": "ntfs", "parttype": "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7", "mountpoints": []},
            {"path": "/dev/nvme0n1p2", "type": "part", "size": "99G", "fstype": "BitLocker", "parttype": "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7", "mountpoints": []},
            {"path": "/dev/nvme0n1p3", "type": "part", "size": "99G", "fstype": "crypto_LUKS", "parttype": "0fc63daf-8483-4772-8e79-3d69d8477de4", "mountpoints": []},
            {"path": "/dev/nvme0n1p4", "type": "part", "size": "30G", "fstype": "ext4", "parttype": "4f68bce3-e8cd-4db1-96e7-fbcaf984b709", "mountpoints": []}]},
        {"path": "/dev/sdb", "type": "disk", "size": "1.8T", "tran": "sata", "mountpoints": [], "children": [
            {"path": "/dev/sdb1", "type": "part", "size": "1.5T", "label": "Data", "fstype": "vfat", "parttype": "0xc", "mountpoints": []},
            {"path": "/dev/sdb2", "type": "part", "size": "300M", "fstype": "ntfs", "parttype": "0x27", "mountpoints": []},
            {"path": "/dev/md126", "type": "raid1", "size": "99G", "fstype": "ext4", "mountpoints": []}]},
        {"path": "/dev/sdc", "type": "disk", "size": "14.9G", "tran": "usb", "mountpoints": [], "children": [
            {"path": "/dev/sdc1", "type": "part", "size": "14.9G", "label": "Stick", "fstype": "exfat", "parttype": "0x7", "mountpoints": []}]}]}"#;

    #[test]
    fn partitions_of_the_own_disks() {
        let dir = tempfile::tempdir().unwrap();
        let found = |json: &str| {
            let shown = |part: Partition| {
                let start = part.start.strip_prefix(dir.path()).unwrap().to_owned();
                let start = start.to_string_lossy().into_owned();
                (part.name, part.size, start, part.open)
            };
            let found = partitions(json, dir.path()).into_iter().map(shown);
            found.collect::<Vec<_>>()
        };
        let part = |name: &str, size: &str, start: &str, open| {
            (name.to_owned(), size.to_owned(), start.to_owned(), open)
        };
        let twins = [
            part("Data", "1.5 TB · nvme0n1p1", "nvme0n1p1", false),
            part("Data", "1.5 TB · sdb1", "sdb1", false),
        ];
        let mut expected = vec![part("NTFS", "540 GB", "sda3", false)];
        expected.extend(twins);
        assert_eq!(found(LAPTOP), expected);
        // Open, it shows what is on it.
        let closed = r#""ebd0a0a2-b9e5-4433-87c0-68b6b72699c7", "mountpoints": []"#;
        let root = dir.path().join("sda3");
        let mounted = |at: &str| {
            let open = closed.replace("[]", &format!("[\"{at}\"]"));
            found(&LAPTOP.replacen(closed, &open, 1)).remove(0)
        };
        let at = root.to_str().unwrap();
        std::fs::create_dir_all(root.join("Users")).unwrap();
        assert_eq!(mounted(at), part("NTFS", "540 GB", "sda3", true));
        std::fs::create_dir_all(root.join("Windows/System32")).unwrap();
        assert_eq!(mounted(at), part("Windows", "540 GB", "sda3/Users", true));
        std::fs::remove_dir(root.join("Users")).unwrap();
        assert_eq!(mounted(at), part("Windows", "540 GB", "sda3", true));
        // Mounted elsewhere, it is in use by the system.
        assert_eq!(mounted("/srv").0, "Data");
        assert!(found("lsblk: failed").is_empty());
        // Eject only knows the USB drive.
        let drives = volumes(LAPTOP);
        assert_eq!(drives.len(), 1);
        assert_eq!(drives[0].disk, "/dev/sdc");
    }

    /// Runs image/open-partition.sh without root on what `LAPTOP` describes. The
    /// programs that it calls are fakes, which note what would be mounted.
    #[test]
    fn the_helper_opens_only_what_is_listed_and_read_only() {
        const FAKES: &str = r#"
            printf '#!/bin/sh\ngrep "^$3 $2 " "$DIR/table" | cut -d" " -f3-\n' > lsblk
            printf '#!/bin/sh\ntest -e "$2/open"\n' > mountpoint
            for name in blockdev mount; do
                printf '#!/bin/sh\necho "%s $*" >> "$DIR/calls"\n' $name > $name
            done
            chmod +x lsblk mountpoint blockdev mount"#;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        let mut table = String::new();
        let devices: Devices = serde_json::from_str(LAPTOP).unwrap();
        for disk in &devices.blockdevices {
            for part in std::iter::once(disk).chain(&disk.children) {
                let text = |value: &Option<String>| value.clone().unwrap_or_default();
                for (column, value) in [
                    ("TYPE", text(&part.kind)),
                    ("TRAN", text(&disk.tran)),
                    ("FSTYPE", text(&part.fstype)),
                    ("PARTTYPE", text(&part.parttype)),
                    ("MOUNTPOINTS", part.mounts().join(" ")),
                ] {
                    table += &format!("{} {column} {value}\n", part.path);
                }
            }
        }
        std::fs::write(dir.path().join("table"), table).unwrap();
        let script = include_str!("../../../../image/open-partition.sh")
            .replace("PATH=/usr/sbin:", &format!("PATH={path}:/usr/sbin:"))
            .replace("/run/pctv", &format!("{path}/run"));
        let run = |code: &str, args: &[&str]| {
            let mut bash = Command::new("bash");
            bash.args(["-c", code, "open-partition.sh"]).args(args);
            bash.current_dir(path).env("DIR", path);
            bash.stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .code()
        };
        assert_eq!(run(FAKES, &[]), Some(0));
        let calls = || std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();

        let refused = "sda sda1 sda2 sda4 sda5 sda6 sda7 sdb2 sdc1 md126 sdz9 \
            nvme0n1 nvme0n1p2 nvme0n1p3 nvme0n1p4 /dev/sda3 ../dev/sda3 sda3;id SDA3 -o";
        let odd = ["", "sda3 ", "sda3\nsda6", "sda3,rw"];
        for name in refused.split(' ').chain(odd) {
            assert_eq!(run(&script, &[name]), Some(2), "{name:?}");
        }
        for args in [&[][..], &["sda3", "rw"], &["-o", "rw", "sda3"]] {
            assert_eq!(run(&script, args), Some(2), "{args:?}");
        }
        assert_eq!(calls(), "");

        let safe = "ro,nosuid,nodev,noexec";
        for (name, kind, more) in [
            ("sda3", "ntfs3", ""),
            ("nvme0n1p1", "ntfs3", ""),
            ("sdb1", "vfat", ",utf8=1"),
        ] {
            assert_eq!(run(&script, &[name]), Some(0));
            let device = format!("/dev/{name}");
            assert_eq!(
                calls(),
                format!(
                    "blockdev --setro {device}\n\
                     mount -t {kind} -o {safe}{more} {device} {path}/run/{name}\n"
                )
            );
            std::fs::remove_file(dir.path().join("calls")).unwrap();
        }
        // What is open already is left as it is.
        std::fs::write(dir.path().join("run/sda3/open"), "").unwrap();
        assert_eq!((run(&script, &["sda3"]), calls()), (Some(0), String::new()));
        let listed = partitions(LAPTOP, Path::new(PARTITIONS));
        let listed: Vec<_> = listed.iter().map(|part| &*part.id).collect();
        assert_eq!(listed, ["sda3", "nvme0n1p1", "sdb1"]);
    }

    /// The columns decide whether partitions come in their drive or beside it.
    #[test]
    fn lsblk_puts_partitions_in_their_drive() {
        let entries = std::fs::read_dir("/sys/class/block").into_iter();
        let mut entries = entries.flatten().flatten();
        let partitions = entries.any(|entry| entry.path().join("partition").exists());
        if !partitions || Command::new("lsblk").arg("--version").output().is_err() {
            return;
        }
        let devices: Devices = serde_json::from_str(&lsblk()).unwrap();
        let mut disks = devices.blockdevices.iter();
        assert!(disks.any(|disk| !disk.children.is_empty()));
    }
}
