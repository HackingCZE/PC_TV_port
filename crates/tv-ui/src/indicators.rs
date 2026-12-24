//! The state behind the icons beside the clock and the quick panel: the volume
//! as PipeWire has it, the network and Bluetooth. `sound` looks after the
//! outputs on the same thread as the volume.
use crate::sound::{self, Choice, Sound};
use crate::{MenuWindow, Ui, i18n::t};
use slint::ComponentHandle;
use std::process::Command;
use std::sync::{
    OnceLock,
    atomic::{AtomicU32, Ordering},
    mpsc::{self, RecvTimeoutError, Sender},
};
use std::{thread, time::Duration};

pub const SINK: &str = "@DEFAULT_AUDIO_SINK@";

pub enum Change {
    Volume(i32),
    Mute(bool),
    /// The output chosen in Settings, None to follow the picture.
    Output(Option<Choice>),
    /// Something about the outputs is different.
    Look,
}

static CHANGES: OnceLock<Sender<Change>> = OnceLock::new();

/// How often the user has changed the volume or the mute.
static PRESSED: AtomicU32 = AtomicU32::new(0);

#[derive(Debug, Default, PartialEq)]
struct Network {
    cable: bool,
    /// Empty without a connection.
    name: String,
    internet: bool,
}

pub fn run(name: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(name).env("LC_ALL", "C").args(args).output();
    let output = output.ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `Volume: 0.45 [MUTED]` as percent. PipeWire can go over 100 %, PC TV does not.
pub fn volume(text: &str) -> Option<(i32, bool)> {
    let value: f32 = text.split_whitespace().nth(1)?.parse().ok()?;
    let percent = (value * 100.).round() as i32;
    Some((percent.clamp(0, 100), text.contains("[MUTED]")))
}

/// The connection in use from `nmcli`. A cable goes before Wi-Fi, as it does
/// in NetworkManager.
fn network(devices: &str, connectivity: &str) -> Network {
    let mut found = Network::default();
    for line in devices.lines() {
        // The name is the last field, so colons in it stay.
        let mut fields = line.splitn(3, ':');
        let (kind, state) = (fields.next(), fields.next());
        let cable = kind == Some("ethernet");
        if state == Some("connected") && (cable || kind == Some("wifi") && found.name.is_empty()) {
            found.cable = cable;
            found.name = fields.next().unwrap_or_default().into();
        }
    }
    found.internet = !found.name.is_empty() && connectivity.trim() == "full";
    found
}

/// The strength from /proc/net/wireless as one to three arcs of the icon.
fn bars(wireless: &str) -> i32 {
    let quality = wireless.lines().nth(2).and_then(|line| {
        let field = line.split_whitespace().nth(2)?;
        field.trim_end_matches('.').parse::<i32>().ok()
    });
    // The kernel counts to 70.
    match quality.unwrap_or(70) {
        ..25 => 1,
        25..45 => 2,
        _ => 3,
    }
}

/// The names in `Device 00:11:22:33:44:55 Headphones`, one line for each.
fn bluetooth(devices: &str) -> String {
    let names = devices
        .lines()
        .filter_map(|line| line.strip_prefix("Device ")?.split_once(' '));
    names.map(|(_, name)| name).collect::<Vec<_>>().join(", ")
}

/// The Bluetooth devices connected. bluetoothctl waits for a service that is
/// not there, so it runs only with an adapter and for two seconds at most.
fn bluetooth_devices() -> String {
    let adapters = std::fs::read_dir("/sys/class/bluetooth");
    if !adapters.is_ok_and(|mut found| found.next().is_some()) {
        return String::new();
    }
    let list = ["2", "bluetoothctl", "devices", "Connected"];
    bluetooth(&run("timeout", &list).unwrap_or_default())
}

/// Changes the sound of the whole system. Without a running reader, such as in
/// a preview, only the interface changes.
pub fn send(change: Change) {
    if let Some(changes) = CHANGES.get() {
        if matches!(change, Change::Volume(_) | Change::Mute(_)) {
            PRESSED.fetch_add(1, Ordering::Relaxed);
        }
        let _ = changes.send(change);
    }
}

/// Reads the state once a second, and after each change. One thread does both,
/// so an old value never replaces a newer one. A key pressed while it reads
/// counts more than what was read.
pub fn watch(window: &MenuWindow) {
    let (send, changes) = mpsc::channel();
    if CHANGES.set(send).is_err() {
        return;
    }
    sound::listen();
    let weak = window.as_weak();
    thread::spawn(move || {
        let (mut sound, mut shown, mut done) = (Sound::load(), None, 0);
        for turn in 0.. {
            let (mut look, mut saved) = (sound.busy(), true);
            let mut next = match changes.recv_timeout(Duration::from_secs(1)) {
                Ok(change) => Some(change),
                Err(RecvTimeoutError::Timeout) => {
                    sound.save_volumes();
                    None
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            while let Some(change) = next {
                if matches!(change, Change::Volume(_) | Change::Mute(_)) {
                    done += 1;
                }
                match change {
                    Change::Volume(percent) => {
                        run("wpctl", &["set-volume", SINK, &format!("{percent}%")]);
                        sound.volume(percent);
                    }
                    Change::Mute(muted) => {
                        run("wpctl", &["set-mute", SINK, if muted { "1" } else { "0" }]);
                        sound.mute(muted);
                    }
                    Change::Output(choice) => {
                        saved = sound.choose(choice);
                        (look, shown) = (true, None);
                    }
                    Change::Look => look = true,
                }
                next = changes.try_recv().ok();
            }
            // Less often, as these change rarely and ask more programs.
            let slow = turn % 4 == 0;
            let view = if slow || look { sound.look() } else { None };
            let view = view.filter(|view| shown.as_ref() != Some(view));
            if view.is_some() {
                shown = view.clone();
            }
            let level = run("wpctl", &["get-volume", SINK]).and_then(|text| volume(&text));
            let slow = slow.then(|| {
                let fields = ["-t", "-e", "no", "-f", "TYPE,STATE,CONNECTION", "device"];
                let devices = run("nmcli", &fields).unwrap_or_default();
                let reach = run("nmcli", &["networking", "connectivity"]).unwrap_or_default();
                let wireless = std::fs::read_to_string("/proc/net/wireless").unwrap_or_default();
                (network(&devices, &reach), bars(&wireless))
            });
            let shown = weak.upgrade_in_event_loop(move |window| {
                let ui = window.global::<Ui>();
                if let Some((volume, muted)) = level
                    && PRESSED.load(Ordering::Relaxed) == done
                {
                    ui.set_volume(volume);
                    ui.set_silent(muted);
                }
                if let Some(view) = view {
                    view.show(&window);
                }
                if !saved {
                    window.set_message(t("settings.save_error").into());
                }
                if let Some((network, bars)) = slow {
                    ui.set_network(network.name.into());
                    ui.set_cable(network.cable);
                    ui.set_internet(network.internet);
                    ui.set_bars(bars);
                }
            });
            if shown.is_err() {
                return;
            }
        }
    });
    // Only the open quick panel asks for these. They have a thread of their
    // own, as a change of the volume must not wait for bluetoothctl.
    let (ask, asked) = mpsc::sync_channel(1);
    window.global::<Ui>().on_check_bluetooth(move || {
        let _ = ask.try_send(());
    });
    let weak = window.as_weak();
    thread::spawn(move || {
        while asked.recv().is_ok() {
            let names = bluetooth_devices();
            let shown = weak.upgrade_in_event_loop(move |window| {
                window.global::<Ui>().set_bluetooth(names.into());
            });
            if shown.is_err() {
                return;
            }
        }
    });
}

#[test]
fn volume_from_wpctl() {
    assert_eq!(volume("Volume: 0.45\n"), Some((45, false)));
    assert_eq!(volume("Volume: 1.20 [MUTED]\n"), Some((100, true)));
    assert_eq!(volume(""), None);
}

#[test]
fn connected_devices_from_bluetoothctl() {
    let two = "Device AA:BB:CC:DD:EE:FF JBL Flip 5\n[CHG] Controller\nDevice 11:22:33:44:55:66 Pad\n";
    assert_eq!(bluetooth(two), "JBL Flip 5, Pad");
    assert_eq!(bluetooth(""), "");
}

#[test]
fn network_from_nmcli() {
    let wifi = "wifi:connected:Home: 5G\nloopback:connected (externally):lo\nethernet:unavailable:";
    let at_home = network(wifi, "full\n");
    assert_eq!((at_home.name.as_str(), at_home.cable), ("Home: 5G", false));
    assert!(at_home.internet);
    let both = network("wifi:connected:Home\nethernet:connected:Cable", "limited\n");
    assert_eq!((both.name.as_str(), both.cable), ("Cable", true));
    assert!(!both.internet);
    assert_eq!(network("wifi:disconnected:", "none"), Network::default());
    let line = |quality| format!("head\nhead\nwlp19s0: 0000   {quality}.  -42.  -256  0");
    assert_eq!([10, 30, 68].map(|q| bars(&line(q))), [1, 2, 3]);
}
