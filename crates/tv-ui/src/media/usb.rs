//! USB drives. udisks2 mounts each as it is plugged in, under /media, and lets
//! go of it for Eject. image/system.sh allows both to the TV user.
use crate::{MenuWindow, Page, Ui, i18n::t};
use serde::Deserialize;
use slint::ComponentHandle;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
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

static VOLUMES: Mutex<Vec<Volume>> = Mutex::new(Vec::new());
/// Counts the changes of `VOLUMES`, for a list that is open.
static CHANGES: AtomicU32 = AtomicU32::new(0);

#[derive(Deserialize)]
struct Devices {
    blockdevices: Vec<Device>,
}

/// One entry of `lsblk --json`, with its partitions.
#[derive(Deserialize)]
struct Device {
    path: String,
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
    let columns = "NAME,PATH,LABEL,FSTYPE,TRAN,PARTTYPE,MOUNTPOINTS";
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

fn publish(volumes: Vec<Volume>) {
    let mut shown = VOLUMES.lock().unwrap();
    if *shown != volumes {
        *shown = volumes;
        CHANGES.fetch_add(1, Ordering::Relaxed);
    }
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
                publish(read());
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
        publish(read());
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
