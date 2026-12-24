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

fn read() -> Vec<Volume> {
    let columns = "PATH,LABEL,FSTYPE,TRAN,PARTTYPE,MOUNTPOINTS";
    let output = Command::new("lsblk")
        .args(["--json", "-o", columns])
        .output();
    output.map_or_else(
        |_| Vec::new(),
        |output| volumes(&String::from_utf8_lossy(&output.stdout)),
    )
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
