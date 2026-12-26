//! The rows of Settings → System → About this device.
//! Whatever cannot be read is shown as a dash, never as a guess.
use crate::i18n::t;
use crate::{MenuWindow, Page, Spec, Ui};
use slint::{ComponentHandle, ModelRc};
use std::{fs, process::Command};

const PACKAGES: [&str; 5] = [
    "google-chrome-stable",
    "libmpv2",
    "xserver-xorg",
    "pipewire",
    "network-manager",
];

pub struct Row {
    pub group: &'static str,
    pub caption: String,
    pub value: String,
}

fn os_name(release: &str) -> Option<&str> {
    let name = release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))?;
    Some(name.trim_matches('"'))
}

/// Model name and the number of logical cores from /proc/cpuinfo.
fn processor(cpuinfo: &str) -> (Option<&str>, usize) {
    let model = cpuinfo
        .lines()
        .find_map(|l| l.strip_prefix("model name")?.split_once(':'))
        .map(|(_, name)| name.trim());
    let cores = cpuinfo
        .lines()
        .filter(|l| l.starts_with("processor"))
        .count();
    (model, cores)
}

/// The version of `name` in `dpkg-query -W -f='${Package} ${Version}\n'` output.
/// A removed package is still listed, with an empty version.
fn version<'a>(output: &'a str, name: &str) -> Option<&'a str> {
    output
        .lines()
        .filter_map(|l| l.split_once(' '))
        .find(|(package, version)| *package == name && !version.is_empty())
        .map(|(_, version)| version)
}

/// Whether a /sys/class/drm/*/status file reports a plugged-in cable.
fn connected(status: &str) -> bool {
    status.trim() == "connected"
}

fn read(path: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.trim().to_string()).filter(|s| !s.is_empty())
}

fn names(dir: &str) -> Vec<String> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<_> = entries
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Reads everything. Runs dpkg-query, so call it off the UI thread.
pub fn collect() -> Vec<Row> {
    let mut rows = Vec::new();
    let mut add = |group: &str, caption: &str, value: Option<String>| {
        rows.push(Row {
            group: t(group),
            caption: caption.into(),
            value: value.unwrap_or_else(|| "—".into()),
        })
    };
    let flag = |on: bool| Some(t(if on { "yes" } else { "no" }).to_string());
    let gib = |bytes: u64| format!("{} GiB", bytes >> 30);

    let software = "about.software";
    add(software, "PC TV", Some(env!("CARGO_PKG_VERSION").into()));
    let release = read("/etc/os-release").unwrap_or_default();
    add(software, t("about.os"), os_name(&release).map(Into::into));
    add(software, "Debian", read("/etc/debian_version"));
    add(
        software,
        t("about.kernel"),
        read("/proc/sys/kernel/osrelease"),
    );

    let listed = Command::new("dpkg-query")
        .args(["-W", "-f=${Package} ${Version}\\n"])
        .args(PACKAGES)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    for name in PACKAGES {
        let found = listed.as_ref().map(|list| {
            version(list, name)
                .unwrap_or(t("about.missing"))
                .to_string()
        });
        add("about.packages", name, found);
    }

    for (caption, file) in [
        ("about.vendor", "sys_vendor"),
        ("about.model", "product_name"),
        ("about.bios", "bios_version"),
    ] {
        let value = read(&format!("/sys/class/dmi/id/{file}"));
        add("about.device", t(caption), value);
    }

    let cpuinfo = read("/proc/cpuinfo").unwrap_or_default();
    let (model, cores) = processor(&cpuinfo);
    add("about.cpu", t("about.model"), model.map(Into::into));
    let cores = (cores > 0).then(|| cores.to_string());
    add("about.cpu", t("about.cores"), cores);

    let ram = crate::device::kib(&read("/proc/meminfo").unwrap_or_default(), "MemTotal:");
    let ram = (ram > 0).then(|| format!("{} GiB", crate::device::gib(ram)));
    add("about.memory", t("about.total"), ram);

    add(
        "about.graphics",
        t("about.model"),
        crate::device::gpu_name(),
    );

    // ponytail: the first disk with a model. Look up the disk under / when
    // a machine with several disks shows the wrong one.
    let model = names("/sys/block")
        .iter()
        .find_map(|disk| read(&format!("/sys/block/{disk}/device/model")));
    add("about.disk", t("about.model"), model);
    let space = crate::device::disk();
    add(
        "about.disk",
        t("about.total"),
        space.map(|(_, all)| gib(all)),
    );
    let free = space.map(|(used, all)| gib(all - used));
    add("about.disk", t("about.free"), free);

    let ports: Vec<_> = names("/sys/class/drm")
        .iter()
        .filter(|name| name.contains("HDMI"))
        .filter_map(|name| read(&format!("/sys/class/drm/{name}/status")))
        .collect();
    let plugged = ports.iter().any(|status| connected(status));
    let hdmi = if ports.is_empty() {
        None
    } else {
        flag(plugged)
    };
    add("about.display", t("about.hdmi"), hdmi);
    let cec = names("/dev").iter().any(|name| name.starts_with("cec"));
    add("about.display", "HDMI-CEC", flag(cec));
    rows
}

/// Shows the page at once and fills in the rows when they have been read.
pub fn open(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    ui.set_about(Default::default());
    ui.set_unlock_count(0);
    crate::navigation::go(&ui, Page::About, 0);
    let language = crate::i18n::current();
    let weak = window.as_weak();
    std::thread::spawn(move || {
        crate::i18n::use_language(language);
        let rows = collect();
        let _ = weak.upgrade_in_event_loop(move |window| {
            let specs: Vec<Spec> = rows
                .into_iter()
                .map(|row| Spec {
                    group: row.group.into(),
                    caption: row.caption.into(),
                    detail: row.value.into(),
                })
                .collect();
            window
                .global::<Ui>()
                .set_about(ModelRc::from(specs.as_slice()));
        });
    });
}

#[test]
fn parses_release_processor_packages_and_ports() {
    let release =
        "NAME=\"Debian GNU/Linux\"\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nID=debian";
    assert_eq!(os_name(release), Some("Debian GNU/Linux 13 (trixie)"));
    assert_eq!(os_name("ID=debian"), None);

    let cpu = "processor\t: 0\nmodel name\t: Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz\n\nprocessor\t: 1\nmodel name\t: Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz\n";
    assert_eq!(
        processor(cpu),
        (Some("Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz"), 2)
    );
    assert_eq!(processor(""), (None, 0));

    // libmpv2 was removed and xserver-xorg was never known to dpkg.
    let listed = "google-chrome-stable 131.0.6778.85-1\nlibmpv2 \npipewire 1.4.2-1\n";
    assert_eq!(
        version(listed, "google-chrome-stable"),
        Some("131.0.6778.85-1")
    );
    assert_eq!(version(listed, "pipewire"), Some("1.4.2-1"));
    assert_eq!(version(listed, "libmpv2"), None);
    assert_eq!(version(listed, "xserver-xorg"), None);

    assert!(connected("connected\n"));
    assert!(!connected("disconnected\n"));
    assert!(!connected(""));
}
