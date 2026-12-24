//! Lines in the system's journal about a sleeping laptop, so that one that
//! turns itself off leaves something to read, see docs/usage.md.
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::{fs, io, thread, time::Duration};

/// How often the power state is written down during sleep.
const EVERY: Duration = Duration::from_secs(600);

/// Dropping it ends the lines of the sleep in progress.
static SLEEP: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);

/// One line in the journal, as `journalctl -t pctv` shows it. The session's own
/// output is no place for it: the next start overwrites `tv-ui.log`.
pub fn log(message: &str) {
    let _ = send(Path::new("/run/systemd/journal/socket"), message);
}

fn send(socket: &Path, message: &str) -> io::Result<usize> {
    let entry = format!("MESSAGE={message}\nSYSLOG_IDENTIFIER=pctv\nPRIORITY=6\n");
    UnixDatagram::unbound()?.send_to(entry.as_bytes(), socket)
}

/// Sleep starts: which one, then the power state now and every ten minutes.
pub fn started(mode: &'static str) {
    let (awake, sleep) = mpsc::channel();
    *SLEEP.lock().unwrap() = Some(awake);
    thread::spawn(move || {
        log(&format!("Sleep starts: {mode}"));
        loop {
            log(&state(Path::new("/sys")));
            if sleep.recv_timeout(EVERY) != Err(mpsc::RecvTimeoutError::Timeout) {
                break;
            }
        }
        log(&format!("Sleep ends, {}", state(Path::new("/sys"))));
    });
}

pub fn ended() {
    SLEEP.lock().unwrap().take();
}

/// The battery, the charger and the highest temperature.
fn state(sys: &Path) -> String {
    let supplies = entries(&sys.join("class/power_supply"));
    let (battery, charger) = (battery(&supplies), charger(&supplies));
    format!(
        "battery {battery}, charger {charger}, hottest {}",
        hottest(sys)
    )
}

fn read(path: PathBuf) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_owned())
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let found = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<_> = found.map(|entry| entry.path()).collect();
    found.sort();
    found
}

fn is_battery(supply: &Path) -> bool {
    read(supply.join("type")).as_deref() == Some("Battery")
}

/// Such as "83 % Discharging", for a laptop with two of them both.
fn battery(supplies: &[PathBuf]) -> String {
    let unknown = || "unknown".to_owned();
    let found: Vec<_> = supplies
        .iter()
        // The battery of a wireless mouse is a supply too, of a device.
        .filter(|s| is_battery(s) && read(s.join("scope")).as_deref() != Some("Device"))
        .map(|s| {
            let level = read(s.join("capacity")).map_or_else(unknown, |c| format!("{c} %"));
            let status = read(s.join("status")).unwrap_or_else(unknown);
            format!("{level} {status}")
        })
        .collect();
    if found.is_empty() {
        return "none".into();
    }
    found.join(" and ")
}

fn charger(supplies: &[PathBuf]) -> &'static str {
    let mut online = supplies
        .iter()
        .filter(|s| !is_battery(s))
        .filter_map(|s| read(s.join("online")))
        .peekable();
    if online.peek().is_none() {
        "unknown"
    } else if online.any(|value| value != "0") {
        "connected"
    } else {
        "not connected"
    }
}

/// The highest temperature and what measured it. Of the chips in hwmon only the
/// processor's are read, because asking a graphics chip that is switched off
/// can switch it on.
fn hottest(sys: &Path) -> String {
    let named = |path: &Path, start: &str| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(start))
    };
    let mut sensors = Vec::new();
    for zone in entries(&sys.join("class/thermal")) {
        if named(&zone, "thermal_zone") {
            sensors.push((read(zone.join("type")), zone.join("temp")));
        }
    }
    for chip in entries(&sys.join("class/hwmon")) {
        let name = read(chip.join("name"));
        if matches!(name.as_deref(), Some("coretemp" | "k10temp")) {
            let inputs = entries(&chip).into_iter();
            sensors.extend(
                inputs
                    .filter(|file| {
                        named(file, "temp") && file.to_string_lossy().ends_with("_input")
                    })
                    .map(|file| (name.clone(), file)),
            );
        }
    }
    sensors
        .into_iter()
        .filter_map(|(name, file)| Some((read(file)?.parse::<i32>().ok()?, name)))
        // In thousandths of a degree. Sensors without a reading give nonsense.
        .filter(|(value, _)| (1..150_000).contains(value))
        .max()
        .map_or("unknown".into(), |(value, name)| {
            format!("{} C ({})", value / 1000, name.unwrap_or_default())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A /sys with these files, under class.
    fn sys(files: &[(&str, &str)]) -> tempfile::TempDir {
        let sys = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = sys.path().join("class").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("{text}\n")).unwrap();
        }
        sys
    }

    #[test]
    fn battery_charger_and_highest_temperature_are_read() {
        let sys = sys(&[
            ("power_supply/AC/type", "Mains"),
            ("power_supply/AC/online", "0"),
            ("power_supply/BAT0/type", "Battery"),
            ("power_supply/BAT0/capacity", "7"),
            ("power_supply/BAT0/status", "Discharging"),
            ("power_supply/hidpp_battery_0/type", "Battery"),
            ("power_supply/hidpp_battery_0/scope", "Device"),
            ("power_supply/hidpp_battery_0/capacity", "90"),
            ("thermal/cooling_device0/type", "Processor"),
            ("thermal/thermal_zone0/type", "acpitz"),
            ("thermal/thermal_zone0/temp", "48000"),
            ("hwmon/hwmon0/name", "k10temp"),
            ("hwmon/hwmon0/temp1_input", "91625"),
            ("hwmon/hwmon0/temp1_crit", "100000"),
        ]);
        assert_eq!(
            state(sys.path()),
            "battery 7 % Discharging, charger not connected, hottest 91 C (k10temp)"
        );
    }

    #[test]
    fn a_charger_on_usb_and_two_batteries_are_read() {
        let sys = sys(&[
            ("power_supply/AC/type", "Mains"),
            ("power_supply/AC/online", "0"),
            ("power_supply/BAT0/type", "Battery"),
            ("power_supply/BAT0/capacity", "80"),
            ("power_supply/BAT0/status", "Not charging"),
            ("power_supply/BAT1/type", "Battery"),
            ("power_supply/ucsi-source-psy-1/type", "USB"),
            ("power_supply/ucsi-source-psy-1/online", "1"),
        ]);
        assert_eq!(
            state(sys.path()),
            "battery 80 % Not charging and unknown unknown, charger connected, hottest unknown"
        );
    }

    #[test]
    fn missing_readings_and_nonsense_are_no_temperature() {
        let empty = "battery none, charger unknown, hottest unknown";
        assert_eq!(state(sys(&[]).path()), empty);
        let sys = sys(&[
            ("thermal/thermal_zone0/type", "acpitz"),
            ("thermal/thermal_zone0/temp", "-273200"),
            ("thermal/thermal_zone1/type", "iwlwifi_1"),
            ("thermal/thermal_zone1/temp", "255000"),
            // A graphics chip is not asked.
            ("hwmon/hwmon0/name", "amdgpu"),
            ("hwmon/hwmon0/temp1_input", "60000"),
        ]);
        assert_eq!(state(sys.path()), empty);
    }

    #[test]
    fn a_line_reaches_the_journal_under_the_name_pctv() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("socket");
        let journal = UnixDatagram::bind(&path).unwrap();
        send(&path, "Sleep starts: standby").unwrap();
        let mut buffer = [0; 200];
        let length = journal.recv(&mut buffer).unwrap();
        assert_eq!(
            &buffer[..length],
            b"MESSAGE=Sleep starts: standby\nSYSLOG_IDENTIFIER=pctv\nPRIORITY=6\n"
        );
    }
}
