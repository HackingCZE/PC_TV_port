use crate::i18n::t;
use crate::{Device, MenuWindow, Section, Task, Ui};
use nvml_wrapper::Nvml;
use slint::{ComponentHandle, Model, ModelRc};
use std::path::{Path, PathBuf};
use std::{collections::HashMap, fs, process::Command, sync::mpsc, thread, time::Instant};

#[derive(Default)]
struct Probe {
    last: Option<(u64, u64)>,
    ticks: HashMap<(u32, u64), u64>,
    nvml: Option<Nvml>,
    card: Option<(PathBuf, String)>,
    slept: Option<(u64, Instant)>,
}

struct Process {
    name: String,
    pid: u32,
    rss: u64,
    busy: f64,
}

struct Sample {
    cpu: Option<f64>,
    tasks: Vec<Process>,
    ram: [u64; 4],
    gpu_label: String,
    gpu: Option<u32>,
    disk: Option<(u64, u64)>,
}

pub(crate) fn kib(data: &str, field: &str) -> u64 {
    data.lines()
        .find_map(|l| {
            l.strip_prefix(field)?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .unwrap_or_default()
}

fn breakdown(data: &str) -> [u64; 4] {
    let total = kib(data, "MemTotal:");
    let available = kib(data, "MemAvailable:").min(total);
    let used = total - available;
    let anon = kib(data, "AnonPages:").min(used);
    let kernel = (kib(data, "SUnreclaim:") + kib(data, "KernelStack:") + kib(data, "PageTables:"))
        .min(used - anon);
    [anon, kernel, used - anon - kernel, available]
}

fn process_stat(line: &str) -> Option<(String, u64, u64)> {
    // comm can contain spaces and parentheses. The remaining fields start at state (3).
    let (name, rest) = line.split_once('(')?.1.rsplit_once(") ")?;
    let fields: Vec<_> = rest.split_whitespace().collect();
    let number = |i: usize| fields.get(i)?.parse::<u64>().ok();
    Some((name.into(), number(19)?, number(11)? + number(12)?))
}

/// The name and the load of an NVIDIA card.
fn nvidia(nvml: Option<&Nvml>) -> Option<(String, Option<u32>)> {
    let device = nvml?.device_by_index(0).ok()?;
    let mut name = device
        .name()
        .unwrap_or_else(|_| "NVIDIA".into())
        .replace("NVIDIA GeForce ", "");
    if let Ok(mem) = device.memory_info() {
        name.push_str(&format!(
            " · {:.1}/{:.0} GiB",
            mem.used as f64 / 1073741824.,
            mem.total as f64 / 1073741824.
        ));
    }
    Some((name, device.utilization_rates().ok().map(|u| u.gpu)))
}

fn number(path: PathBuf) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Percent busy as amdgpu reports it. The older `radeon` driver does not.
fn busy(card: &Path) -> Option<u32> {
    Some(number(card.join("device/gpu_busy_percent"))? as u32)
}

/// Milliseconds an Intel card has slept (RC6). Its driver reports no load, but
/// the card works whenever it does not sleep.
fn slept(card: &Path) -> Option<u64> {
    let files = ["gt/gt0/rc6_residency_ms", "power/rc6_residency_ms"];
    files.iter().find_map(|file| number(card.join(file)))
}

/// Percent of `ms` that the card did not sleep.
fn awake(slept: u64, ms: u128) -> u32 {
    (100 - (100 * u128::from(slept) / ms.max(1)).min(100)) as u32
}

/// "Broadwell-U GT2 [HD Graphics 5500]" of vendor 0x8086 is "Intel HD Graphics 5500".
fn short(vendor: &str, model: &str) -> String {
    let vendor = match vendor.trim() {
        "0x8086" => "Intel ",
        "0x1002" => "AMD ",
        _ => "",
    };
    let model = model.trim().trim_end_matches(']');
    format!("{vendor}{}", model.rsplit('[').next().unwrap_or(model))
}

/// The kernel's graphics card and its name, the first whose load can be read
/// if there are more.
fn card() -> Option<(PathBuf, String)> {
    let cards = (0..8).map(|i| PathBuf::from(format!("/sys/class/drm/card{i}")));
    let cards: Vec<_> = cards.filter(|c| c.join("device/vendor").exists()).collect();
    let measured = cards
        .iter()
        .find(|c| busy(c).or(slept(c).map(|_| 0)).is_some());
    let card = measured.or(cards.first())?;
    let vendor = fs::read_to_string(card.join("device/vendor")).unwrap_or_default();
    let model = Command::new("udevadm")
        .args(["info", "-q", "property", "--value"])
        .arg("--property=ID_MODEL_FROM_DATABASE")
        .arg(card.join("device"))
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
    let name = short(&vendor, &model.unwrap_or_default());
    let name = if name.trim().is_empty() {
        t("gpu").into()
    } else {
        name
    };
    Some((card.clone(), name))
}

/// Used and total bytes of the root file system.
pub(crate) fn disk() -> Option<(u64, u64)> {
    let s = rustix::fs::statvfs("/").ok()?;
    Some((
        (s.f_blocks - s.f_bfree) * s.f_frsize,
        s.f_blocks * s.f_frsize,
    ))
}

fn nvml() -> Option<Nvml> {
    let wsl = Path::new("/usr/lib/wsl/lib/libnvidia-ml.so.1");
    if wsl.is_file() {
        Nvml::builder().lib_path(wsl.as_os_str()).init().ok()
    } else {
        Nvml::init().ok()
    }
}

/// The graphics card for the About page, without its memory in use.
pub(crate) fn gpu_name() -> Option<String> {
    let Some((label, _)) = nvidia(nvml().as_ref()) else {
        return Some(card()?.1);
    };
    Some(label.split(" · ").next()?.to_string())
}

impl Probe {
    /// The card's name and load. Intel's needs the sample before.
    fn gpu(&mut self) -> (String, Option<u32>) {
        if let Some(found) = nvidia(self.nvml.as_ref()) {
            return found;
        }
        let Some((card, name)) = &self.card else {
            return (t("gpu.missing").into(), None);
        };
        if let Some(load) = busy(card) {
            return (name.clone(), Some(load));
        }
        let Some(now) = slept(card) else {
            return (name.clone(), None);
        };
        let before = self.slept.replace((now, Instant::now()));
        let load = before.map(|(ms, at)| awake(now.saturating_sub(ms), at.elapsed().as_millis()));
        (name.clone(), load)
    }

    fn sample(&mut self) -> Sample {
        let cpu = fs::read_to_string("/proc/stat").unwrap_or_default();
        let fields: Vec<u64> = cpu
            .lines()
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .skip(1)
            .take(8)
            .filter_map(|s| s.parse().ok())
            .collect();
        let total = fields.iter().sum::<u64>();
        let idle = fields.get(3..5).unwrap_or_default().iter().sum::<u64>();
        let (old, old_idle) = self.last.replace((total, idle)).unwrap_or((total, idle));
        let dt = total.saturating_sub(old);
        let busy = dt.saturating_sub(idle.saturating_sub(old_idle));
        let mut tasks = Vec::new();
        let mut ticks = HashMap::new();
        for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let Some((name, start, time)) = fs::read_to_string(entry.path().join("stat"))
                .ok()
                .and_then(|s| process_stat(&s))
            else {
                continue;
            };
            let rss = fs::read_to_string(entry.path().join("status"))
                .map(|s| kib(&s, "VmRSS:"))
                .unwrap_or_default();
            if rss == 0 {
                continue;
            }
            let key = (pid, start);
            let delta = time.saturating_sub(*self.ticks.get(&key).unwrap_or(&time));
            ticks.insert(key, time);
            tasks.push(Process {
                name,
                pid,
                rss,
                busy: (100. * delta as f64 / dt.max(1) as f64).min(100.),
            });
        }
        self.ticks = ticks;
        let (gpu_label, gpu) = self.gpu();
        Sample {
            cpu: (dt > 0).then(|| 100. * busy as f64 / dt as f64),
            tasks,
            ram: breakdown(&fs::read_to_string("/proc/meminfo").unwrap_or_default()),
            gpu_label,
            gpu,
            disk: disk(),
        }
    }
}

pub(crate) fn gib(kib: u64) -> String {
    format!("{:.1}", kib as f64 / 1048576.).replace('.', t("decimal"))
}

fn display(view: &Device, mut data: Sample) {
    let total: u64 = data.ram.iter().sum();
    let used = total - data.ram[3];
    let fractions = data.ram.map(|n| n as f32 / total.max(1) as f32);
    view.set_split(ModelRc::from(&fractions[..]));
    view.set_values(ModelRc::from(
        &data.ram.map(|n| slint::SharedString::from(gib(n)))[..],
    ));
    view.set_summary(
        format!(
            "{} / {} GiB   ·   {:.0} %",
            gib(used),
            gib(total),
            100. * used as f64 / total.max(1) as f64
        )
        .into(),
    );
    view.set_cpu(data.cpu.unwrap_or(-1.) as f32);
    view.set_graphics(data.gpu.map_or(-1., |v| v as f32));
    view.set_card_name(data.gpu_label.into());
    if let Some((used, total)) = data.disk {
        view.set_disk(100. * used as f32 / total.max(1) as f32);
        view.set_storage(format!("{} / {} GiB", used >> 30, total >> 30).into());
    }
    let by_cpu = view.get_by_cpu();
    data.tasks.sort_unstable_by(|a, b| {
        let ram = b.rss.cmp(&a.rss);
        let load = b.busy.total_cmp(&a.busy);
        if by_cpu {
            load.then(ram)
        } else {
            ram.then(load)
        }
        .then(a.pid.cmp(&b.pid))
    });
    let rows: Vec<_> = data
        .tasks
        .into_iter()
        .map(|p| Task {
            name: p.name.into(),
            pid: p.pid as i32,
            load: if data.cpu.is_some() {
                format!("{:.1} %", p.busy).replace('.', t("decimal")).into()
            } else {
                "—".into()
            },
            ram: format!("{:.1} MiB", p.rss as f64 / 1024.)
                .replace('.', t("decimal"))
                .into(),
            fraction: p.rss as f32 / total.max(1) as f32,
        })
        .collect();
    view.set_tasks(ModelRc::from(rows.as_slice()));
}

pub fn navigate(window: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let view = window.global::<Device>();
    let last = 11 + view.get_tasks().row_count() as i32;
    match (id, dx, dy) {
        (12.., -1, _) => id,
        (10 | 11, _, 1) if last >= 12 => 12,
        (10 | 11, _, _) => (id + dx).clamp(10, 11),
        (12, _, -1) => 10 + i32::from(view.get_by_cpu()),
        _ => (id + dy).clamp(12, last.max(12)),
    }
}

pub fn activate(window: &MenuWindow, id: i32) {
    if matches!(id, 10 | 11) {
        let view = window.global::<Device>();
        view.set_by_cpu(id == 11);
        view.invoke_refresh();
    }
}

pub fn attach(window: &MenuWindow) {
    let (tx, rx) = mpsc::sync_channel(1);
    let weak = window.as_weak();
    window.global::<Device>().on_refresh(move || {
        let _ = tx.try_send(crate::i18n::current());
    });
    thread::spawn(move || {
        let mut probe = Probe::default();
        let mut initialized = false;
        while let Ok(language) = rx.recv() {
            crate::i18n::use_language(language);
            if !initialized {
                probe.nvml = nvml();
                probe.card = card();
                initialized = true;
            }
            let data = probe.sample();
            if weak
                .upgrade_in_event_loop(move |window| {
                    let ui = window.global::<Ui>();
                    if ui.get_page() == crate::Page::Settings
                        && matches!(ui.get_section(), Section::Device | Section::Tasks)
                    {
                        let last = 11 + data.tasks.len() as i32;
                        display(&window.global::<Device>(), data);
                        if ui.get_focus_id() > last {
                            ui.set_focus_id(last);
                        }
                    }
                })
                .is_err()
            {
                break;
            }
        }
    });
}

#[test]
fn graphics_card_names_and_intel_load() {
    let intel = short("0x8086\n", "Broadwell-U GT2 [HD Graphics 5500]\n");
    assert_eq!(intel, "Intel HD Graphics 5500");
    let amd = short("0x1002\n", "Mullins [Radeon R4/R5 Graphics]\n");
    assert_eq!(amd, "AMD Radeon R4/R5 Graphics");
    assert_eq!(
        short("0x80ee", "VirtualBox Graphics Adapter"),
        "VirtualBox Graphics Adapter"
    );
    // Slept all second, a quarter of it, not at all, and a little longer than
    // the clock measured.
    assert_eq!(
        [1000, 250, 0, 1010].map(|ms| awake(ms, 1000)),
        [0, 75, 100, 0]
    );
    // The file of a newer kernel comes first, and neither means no load.
    let card = tempfile::tempdir().unwrap();
    assert_eq!((slept(card.path()), busy(card.path())), (None, None));
    for (dir, ms) in [("power", "5\n"), ("gt/gt0", "7\n")] {
        fs::create_dir_all(card.path().join(dir)).unwrap();
        fs::write(card.path().join(dir).join("rc6_residency_ms"), ms).unwrap();
    }
    assert_eq!(slept(card.path()), Some(7));
}

#[test]
fn memory_groups_and_process_names() {
    assert_eq!(
        breakdown("MemTotal: 100 kB\nMemAvailable: 45 kB\nAnonPages: 40 kB\nSUnreclaim: 5 kB"),
        [40, 5, 10, 45]
    );
    assert_eq!(
        process_stat("42 (test ) name) R 1 2 3 4 5 6 7 8 9 10 12 13 14 15 16 17 18 19 20").unwrap(),
        ("test ) name".into(), 20, 25)
    );
}
