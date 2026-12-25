use crate::{RadioItem, i18n::t};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    net::Ipv4Addr,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Radio {
    pub label: String,
    pub detail: String,
    pub enabled: Option<bool>,
    pub devices: Vec<RadioItem>,
}

pub(super) fn wsl() -> bool {
    std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::env::var_os("WSL_INTEROP").is_some()
        || std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .is_ok_and(|s| s.to_lowercase().contains("microsoft"))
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

#[derive(Deserialize, Default)]
#[serde(default)]
struct Endpoint {
    name: String,
    id: String,
    detail: String,
    security: String,
    paired: bool,
    connected: bool,
}

#[derive(Deserialize)]
struct Host {
    adapter: String,
    status: String,
    detail: String,
    items: Vec<Endpoint>,
}

fn windows(request: serde_json::Value) -> Option<Vec<u8>> {
    // The script is fixed. SSIDs, device IDs and secrets are data on stdin.
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            include_str!("windows.ps1"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(input) = child.stdin.take() {
        let _ = serde_json::to_writer(input, &request);
    }
    let out = child.wait_with_output().ok()?;
    out.status.success().then_some(out.stdout)
}

pub fn missing(tab: i32) -> &'static str {
    t(match tab {
        1 => "net.no_bt",
        2 => "net.no_lan",
        _ => "net.no_wifi",
    })
}

fn host_radio(host: Host, tab: i32) -> Radio {
    let label = if host.adapter.is_empty() {
        missing(tab).into()
    } else {
        host.adapter
    };
    let status = match host.status.as_str() {
        "connected" => t("connected"),
        "off" => t("off"),
        "on" => t("on"),
        "cable" => t("net.cable"),
        "disconnected" => t("net.disconnected"),
        "access" => t("net.access"),
        "bt_access" => t("net.bt_access"),
        _ => "",
    };
    let detail = if host.detail.is_empty() {
        status.into()
    } else {
        format!("{status}  ·  {}", host.detail)
    };
    let mut devices = Vec::<RadioItem>::new();
    for item in host.items {
        let security = match item.security.as_str() {
            "Open80211" | "Open" => "",
            "WpaPsk" => "WPA",
            "RsnaPsk" => "WPA2",
            "Wpa3Sae" => "WPA3",
            s => s,
        };
        let details = match tab {
            0 => format!(
                "{}  ·  {}",
                item.detail,
                if security.is_empty() {
                    t("net.open")
                } else {
                    security
                }
            ),
            1 => t(if item.connected {
                "connected"
            } else if item.paired {
                "paired"
            } else {
                "net.nearby"
            })
            .into(),
            _ if !item.connected => t("net.cable").into(),
            _ => item.detail,
        };
        let device = RadioItem {
            name: item.name.into(),
            id: item.id.into(),
            detail: details.into(),
            connected: item.connected,
            paired: item.paired,
            security: security.into(),
        };
        if tab == 0
            && let Some(old) = devices
                .iter_mut()
                .find(|d| d.name == device.name && d.security == device.security)
        {
            if device.connected {
                *old = device;
            }
        } else {
            devices.push(device);
        }
    }
    Radio {
        label,
        detail,
        enabled: None,
        devices,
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
            security: if security == "--" { "" } else { security }.into(),
            paired: false,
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
                paired: paired.contains(id),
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

/// Whether NetworkManager is connecting a Wi-Fi adapter, such as one just
/// plugged in, to a saved network.
pub(super) fn wifi_connecting() -> bool {
    run("nmcli", &["-t", "-f", "TYPE,STATE", "device", "status"])
        .is_some_and(|s| s.lines().any(|l| l.starts_with("wifi:connecting")))
}

/// Whether a cable is plugged into the port, connected or not.
pub(super) fn carrier(port: &str) -> bool {
    std::fs::read_to_string(format!("/sys/class/net/{port}/carrier")).is_ok_and(|s| s.trim() == "1")
}

fn ethernet() -> Option<Radio> {
    let mut devices = Vec::new();
    for line in run(
        "nmcli",
        &["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"],
    )?
    .lines()
    {
        let mut fields = line.split(':');
        let Some(port) = fields.next() else { continue };
        if fields.next() != Some("ethernet") {
            continue;
        }
        let active = fields.next() == Some("connected");
        let info = if active {
            t("connected")
        } else if carrier(port) {
            t("connect")
        } else {
            t("net.cable")
        };
        devices.push(RadioItem {
            name: port.into(),
            id: port.into(),
            connected: active,
            detail: info.into(),
            ..Default::default()
        });
    }
    if devices.is_empty() {
        return None;
    }
    let state = if devices.iter().any(|d| d.connected) {
        "connected"
    } else if devices.iter().any(|d| carrier(&d.id)) {
        "net.none"
    } else {
        "net.cable"
    };
    Some(Radio {
        label: "Ethernet".into(),
        detail: t(state).into(),
        enabled: None,
        devices,
    })
}

/// The first IPv4 address in what nmcli or windows.ps1 says about a port.
fn ipv4(text: &str) -> Option<String> {
    let found = text
        .split(['/', ' ', '\n'])
        .find(|s| s.parse::<Ipv4Addr>().is_ok());
    found.map(Into::into)
}

/// The address of a network port in use.
pub(super) fn address(port: &RadioItem) -> Option<String> {
    if wsl() {
        return ipv4(&port.detail);
    }
    ipv4(&run(
        "nmcli",
        &["-g", "IP4.ADDRESS", "device", "show", &port.id],
    )?)
}

pub(super) fn read(tab: i32, scan: bool) -> Option<Radio> {
    if wsl() {
        let bytes = windows(serde_json::json!({"tab":tab,"scan":scan}))?;
        let host = serde_json::from_slice(&bytes).ok()?;
        return Some(host_radio(host, tab));
    }
    match tab {
        1 => linux_bluetooth(scan),
        2 => ethernet(),
        _ => linux_wifi(scan),
    }
}

pub(super) enum Action {
    Refresh(bool),
    Power(bool),
    Connect(RadioItem, String),
}

pub(super) fn execute(tab: i32, action: Action) -> bool {
    if wsl() {
        return match action {
            Action::Refresh(_)=>true,
            Action::Connect(device, password)=>windows(serde_json::json!({
                "tab":tab,"join":true,"id":device.id.as_str(),"name":device.name.as_str(),"password":password
            })).is_some(),
            _=>false,
        };
    }
    match action {
        Action::Refresh(_) => true,
        Action::Power(enable) => {
            let state = if enable { "on" } else { "off" };
            if tab == 1 {
                run("bluetoothctl", &["power", state]).is_some()
            } else {
                run("nmcli", &["radio", "wifi", state]).is_some()
            }
        }
        Action::Connect(device, _) if tab == 2 => run(
            "nmcli",
            &["--wait", "25", "device", "connect", device.id.as_str()],
        )
        .is_some(),
        Action::Connect(device, _) if tab == 1 => {
            let id = device.id.as_str();
            if device.connected {
                return run("bluetoothctl", &["disconnect", id])
                    .is_some_and(|s| s.to_lowercase().contains("successful"));
            }
            if !device.paired {
                return run("bluetoothctl", &["--timeout", "40", "pair", id])
                    .is_some_and(|s| s.contains("Pairing successful"));
            }
            run("bluetoothctl", &["--timeout", "15", "connect", id])
                .is_some_and(|s| s.contains("Connection successful"))
        }
        Action::Connect(device, password) => join(&device.name, &password).is_ok(),
    }
}

/// Why joining a Wi-Fi network failed.
#[derive(Debug, PartialEq)]
pub enum Failure {
    /// The network refused the password, or wanted one and got none.
    Password,
    /// No network of that name is in reach.
    Gone,
    /// It took longer than nmcli waits, or longer than `join` lets it run.
    Timeout,
    Other,
}

/// Why `nmcli device wifi connect` failed, from its exit status, see EXIT
/// STATUS in nmcli(1), and what it wrote to stderr.
fn failure(code: Option<i32>, error: &str) -> Failure {
    match code {
        _ if error.contains("Secrets were required") => Failure::Password,
        // After a wrong password NetworkManager asks for it again, and nmcli
        // quits with 1 and says nothing when it finds stdin closed.
        Some(1) if error.trim().is_empty() => Failure::Password,
        Some(3) => Failure::Timeout,
        Some(10) => Failure::Gone,
        _ if error.contains("could not be found") => Failure::Gone,
        _ => Failure::Other,
    }
}

/// Joins the Wi-Fi network `ssid` with nmcli. The password is answered to
/// nmcli's prompt on stdin, so it stays out of process arguments, files and
/// logs. nmcli gives up after 25 seconds, and is stopped after 40 should it
/// hang anyway, so a wait for it always ends.
pub fn join(ssid: &str, password: &str) -> Result<(), Failure> {
    let mut cmd = Command::new("nmcli");
    cmd.env("LC_ALL", "C").args(["--wait", "25"]);
    if !password.is_empty() {
        cmd.arg("--ask");
    }
    let mut child = cmd
        .args(["device", "wifi", "connect", ssid])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| Failure::Other)?;
    if let Some(mut input) = child.stdin.take()
        && !password.is_empty()
    {
        let _ = writeln!(input, "{password}");
    }
    let deadline = Instant::now() + Duration::from_secs(40);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(200)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failure::Timeout);
            }
        }
    };
    if status.success() {
        return Ok(());
    }
    let mut error = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut error);
    }
    Err(failure(status.code(), &error))
}

#[test]
fn network_join_failures_from_nmcli() {
    let secrets = "Error: Connection activation failed: Secrets were required, but not provided.";
    assert_eq!(failure(Some(4), secrets), Failure::Password);
    assert_eq!(failure(Some(1), ""), Failure::Password);
    assert_eq!(
        failure(Some(3), "Error: Timeout 25 sec expired."),
        Failure::Timeout
    );
    let gone = "Error: No network with SSID 'Cafe' found.";
    assert_eq!(failure(Some(10), gone), Failure::Gone);
    let lost = "Error: Connection activation failed: The Wi-Fi network could not be found.";
    assert_eq!(failure(Some(4), lost), Failure::Gone);
    assert_eq!(
        failure(Some(1), "Error: No Wi-Fi device found."),
        Failure::Other
    );
}

#[test]
fn network_port_address() {
    let found = |text| ipv4(text).unwrap_or_default();
    assert_eq!(found("192.0.2.7/24 | 10.0.0.2/8"), "192.0.2.7");
    assert_eq!(found("1 Gbps  192.0.2.7"), "192.0.2.7");
    assert_eq!(found("1 Gbps  "), "");
}

#[test]
fn network_wifi_names_and_duplicate_radios() {
    let rows = wifi_list(":90:WPA2:Home:5G\n*:83:WPA2:Home:5G\n:40::Cafe\n:42:WPA2:");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "Home:5G");
    assert!(rows[0].connected && rows[0].security == "WPA2");
    assert!(rows[1].security.is_empty());
}

#[test]
fn network_windows_status_with_and_without_radios() {
    let host = || Host {
        adapter: "USB".into(),
        status: "connected".into(),
        detail: String::new(),
        items: vec![Endpoint {
            name: "Test AP".into(),
            security: "RsnaPsk".into(),
            connected: true,
            ..Default::default()
        }],
    };
    assert_eq!(host_radio(host(), 0).devices[0].security, "WPA2");
    assert!(host_radio(host(), 1).devices[0].connected);
    for tab in 0..=2 {
        let absent = Host {
            adapter: String::new(),
            items: vec![],
            ..host()
        };
        assert_eq!(host_radio(absent, tab).label, missing(tab));
    }
}
