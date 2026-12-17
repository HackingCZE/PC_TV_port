use crate::i18n::t;
use crate::{Device, MenuWindow, Task, Ui};
use nvml_wrapper::Nvml;
use slint::{ComponentHandle, Model, ModelRc};
use std::{collections::HashMap, fs, path::Path, sync::mpsc, thread};

#[derive(Default)]
struct Probe {
    last: Option<(u64, u64)>,
    ticks: HashMap<(u32, u64), u64>,
    nvml: Option<Nvml>,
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

fn gpu(nvml: Option<&Nvml>) -> (String, Option<u32>) {
    if let Some(api) = nvml
        && let Ok(device) = api.device_by_index(0)
    {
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
        return (name, device.utilization_rates().ok().map(|u| u.gpu));
    }
    for i in 0..8 {
        if let Ok(value) =
            fs::read_to_string(format!("/sys/class/drm/card{i}/device/gpu_busy_percent"))
        {
            return (format!("{} {i}", t("gpu")), value.trim().parse().ok());
        }
    }
    (t("gpu.missing").into(), None)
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
/// None when `gpu` found no card it can measure.
pub(crate) fn gpu_name() -> Option<String> {
    let (label, _) = gpu(nvml().as_ref());
    let name = label.split(" · ").next()?;
    (name != t("gpu.missing")).then(|| name.to_string())
}

impl Probe {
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
        let (gpu_label, gpu) = gpu(self.nvml.as_ref());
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
        (10 | 12.., -1, _) => 6,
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
                initialized = true;
            }
            let data = probe.sample();
            if weak
                .upgrade_in_event_loop(move |window| {
                    let ui = window.global::<Ui>();
                    if ui.get_page() == crate::Page::Settings && ui.get_section() == 6 {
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
