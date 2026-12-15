use crate::{RadioItem, i18n::t};
use serde::Deserialize;
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub(super) struct Radio {
    pub label: String,
    pub detail: String,
    pub enabled: Option<bool>,
    pub devices: Vec<RadioItem>,
}

pub(super) fn wsl() -> bool {
    std::env::var_os("WSL_DISTRO_NAME").is_some()
}

fn run(name: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(name)
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned()
    })
}

#[derive(Deserialize)]
struct Paired {
    name: String,
    connected: bool,
}
#[derive(Deserialize)]
struct Host {
    wifi: String,
    associated: bool,
    ssid: String,
    bars: u8,
    ethernet: String,
    bluetooth: String,
    paired: Option<Vec<Paired>>,
}

fn windows(bluetooth: bool) -> Option<Radio> {
    let json = run(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            if bluetooth {
                include_str!("windows.ps1")
            } else {
                concat!("$wifiOnly = $true\n", include_str!("windows.ps1"))
            },
        ],
    )?;
    let host: Host = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    Some(host_radio(host, bluetooth))
}

fn host_radio(host: Host, bluetooth: bool) -> Radio {
    if bluetooth {
        let mut devices = Vec::<RadioItem>::new();
        let detail = t(if host.paired.is_some() {
            "net.windows_bt"
        } else {
            "net.windows_bt_unknown"
        })
        .to_owned();
        for device in host.paired.unwrap_or_default() {
            if let Some(item) = devices.iter_mut().find(|d| d.name.as_str() == device.name) {
                if device.connected {
                    item.connected = true;
                    item.detail = t("connected").into();
                }
                continue;
            }
            devices.push(RadioItem {
                name: device.name.into(),
                connected: device.connected,
                detail: t(if device.connected {
                    "connected"
                } else {
                    "paired"
                })
                .into(),
                ..Default::default()
            });
        }
        let label = if host.bluetooth.is_empty() {
            t("net.unavailable").to_owned()
        } else {
            host.bluetooth
        };
        return Radio {
            label,
            detail,
            enabled: None,
            devices,
        };
    }
    let label = if host.wifi.is_empty() {
        t("net.unavailable").to_owned()
    } else {
        host.wifi
    };
    let mut detail = if !host.associated {
        t("net.disconnected").to_owned()
    } else if host.ssid.is_empty() {
        t("connected").to_owned()
    } else {
        format!("{}  ·  {}/5", host.ssid, host.bars)
    };
    if !host.ethernet.is_empty() {
        detail.push_str(&format!("  ·  Ethernet {}", host.ethernet));
    }
    Radio {
        label,
        detail,
        enabled: None,
        devices: Vec::new(),
    }
}

fn wifi_list(text: &str) -> Vec<RadioItem> {
    let mut rows = Vec::<RadioItem>::new();
    for line in text.lines() {
        // SSID is the final field, so colons in a network name are preserved.
        let mut fields = line.splitn(4, ':');
        let (Some(active), Some(signal), Some(security), Some(ssid)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if ssid.is_empty() || ssid == "--" {
            continue;
        }
        let item = RadioItem {
            name: ssid.into(),
            id: ssid.into(),
            connected: active == "*",
            detail: format!("{signal} %  ·  {security}").into(),
            secure: !matches!(security, "" | "--"),
        };
        if let Some(old) = rows.iter_mut().find(|r| r.name == item.name) {
            if item.connected {
                *old = item;
            }
        } else {
            rows.push(item);
        }
    }
    rows
}

fn linux_wifi(scan: bool) -> Option<Radio> {
    let types = run("nmcli", &["-t", "-f", "TYPE", "device", "status"])?;
    if !types.lines().any(|l| l == "wifi") {
        return None;
    }
    let on = run("nmcli", &["radio", "wifi"])? == "enabled";
    let devices = if on {
        wifi_list(&run(
            "nmcli",
            &[
                "-t",
                "-e",
                "no",
                "-f",
                "IN-USE,SIGNAL,SECURITY,SSID",
                "device",
                "wifi",
                "list",
                "--rescan",
                if scan { "yes" } else { "auto" },
            ],
        )?)
    } else {
        vec![]
    };
    let detail = devices
        .iter()
        .find(|d| d.connected)
        .map(|d| d.name.to_string())
        .unwrap_or_else(|| t(if on { "net.disconnected" } else { "off" }).to_owned());
    Some(Radio {
        label: "Wi-Fi".into(),
        detail,
        enabled: Some(on),
        devices,
    })
}

fn linux_bluetooth(scan: bool) -> Option<Radio> {
    let controller = run("bluetoothctl", &["show"])?;
    let on = controller.contains("Powered: yes");
    if on && scan {
        run("bluetoothctl", &["--timeout", "6", "scan", "on"]);
    }
    let connected = run("bluetoothctl", &["devices", "Connected"]).unwrap_or_default();
    let paired = run("bluetoothctl", &["devices", "Paired"]).unwrap_or_default();
    let mut devices = Vec::new();
    if on {
        for line in run("bluetoothctl", &["devices"])?.lines() {
            let Some((id, name)) = line.strip_prefix("Device ").and_then(|s| s.split_once(' '))
            else {
                continue;
            };
            let active = connected.contains(id);
            let detail = if active {
                "connected"
            } else if paired.contains(id) {
                "paired"
            } else {
                "net.nearby"
            };
            devices.push(RadioItem {
                name: name.into(),
                id: id.into(),
                connected: active,
                detail: t(detail).into(),
                ..Default::default()
            });
        }
    }
    Some(Radio {
        label: "Bluetooth".into(),
        detail: t(if on { "on" } else { "off" }).to_owned(),
        enabled: Some(on),
        devices,
    })
}

pub(super) fn read(bluetooth: bool, scan: bool) -> Option<Radio> {
    if wsl() {
        windows(bluetooth)
    } else if bluetooth {
        linux_bluetooth(scan)
    } else {
        linux_wifi(scan)
    }
}

pub(super) enum Action {
    Refresh(bool),
    Power(bool),
    Connect(String, String),
    Disconnect(String),
    Settings,
}

pub(super) fn execute(bluetooth: bool, action: Action) -> bool {
    match action {
        Action::Refresh(_) => true,
        Action::Settings if wsl() => Command::new("explorer.exe")
            .arg(if bluetooth {
                "ms-settings:bluetooth"
            } else {
                "ms-settings:network-wifi"
            })
            .status()
            .is_ok(),
        _ if wsl() => false,
        Action::Power(enable) => {
            let state = if enable { "on" } else { "off" };
            if bluetooth {
                run("bluetoothctl", &["power", state]).is_some()
            } else {
                run("nmcli", &["radio", "wifi", state]).is_some()
            }
        }
        Action::Connect(id, _) if bluetooth => {
            run("bluetoothctl", &["--timeout", "15", "connect", &id])
                .is_some_and(|s| s.contains("Connection successful"))
        }
        Action::Disconnect(id) if bluetooth => run("bluetoothctl", &["disconnect", &id])
            .is_some_and(|s| s.contains("Successful") || s.contains("successful")),
        Action::Connect(ssid, password) => {
            // Keep the passphrase out of process arguments, files and logs.
            let mut cmd = Command::new("nmcli");
            cmd.args(["--wait", "25"]);
            if !password.is_empty() {
                cmd.arg("--ask");
            }
            let Ok(mut child) = cmd
                .args(["device", "wifi", "connect", &ssid])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return false;
            };
            if let Some(mut input) = child.stdin.take()
                && !password.is_empty()
            {
                let _ = writeln!(input, "{password}");
            }
            child.wait().is_ok_and(|s| s.success())
        }
        _ => false,
    }
}

#[test]
fn network_wifi_names_and_duplicate_radios() {
    let rows = wifi_list(":90:WPA2:Home:5G\n*:83:WPA2:Home:5G\n:40::Cafe\n:42:WPA2:");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "Home:5G");
    assert!(rows[0].connected && rows[0].secure);
    assert!(!rows[1].secure);
}

#[test]
fn network_windows_status_with_and_without_radios() {
    let host = || Host {
        wifi: "USB Wi-Fi".into(),
        associated: true,
        ssid: "Test AP".into(),
        bars: 4,
        ethernet: String::new(),
        bluetooth: "USB Bluetooth".into(),
        paired: Some(vec![Paired {
            name: "Test headset".into(),
            connected: true,
        }]),
    };
    let wifi = host_radio(host(), false);
    assert_eq!(wifi.label, "USB Wi-Fi");
    assert!(wifi.detail.contains("Test AP") && wifi.detail.contains("4/5"));
    let bt = host_radio(host(), true);
    assert_eq!(bt.label, "USB Bluetooth");
    assert!(bt.devices[0].connected);
    let absent = Host {
        wifi: String::new(),
        associated: false,
        ethernet: "100 Mbps".into(),
        ..host()
    };
    let wifi = host_radio(absent, false);
    assert_eq!(wifi.label, t("net.unavailable"));
    assert!(wifi.detail.contains("100 Mbps") && !wifi.detail.contains("Test AP"));
}
