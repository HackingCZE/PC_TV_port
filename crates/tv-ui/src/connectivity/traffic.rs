use std::{fs, net::UdpSocket, process::Command, time::Instant};

#[derive(Default)]
pub(super) struct Traffic {
    previous: Option<(String, [u64; 2], Instant)>,
}

fn interface(routes: &str) -> Option<&str> {
    routes
        .lines()
        .filter_map(|line| {
            let f: Vec<_> = line.split_whitespace().collect();
            if f.len() < 8 {
                return None;
            }
            (f[1] == "00000000"
                && f[7] == "00000000"
                && u32::from_str_radix(f[3], 16).ok()? & 1 != 0)
                .then_some((f[6].parse::<u32>().ok()?, f[0]))
        })
        .min()
        .map(|(_, name)| name)
}

fn counters(devices: &str, name: &str) -> Option<[u64; 2]> {
    devices.lines().find_map(|line| {
        let (device, data) = line.split_once(':')?;
        if device.trim() != name {
            return None;
        }
        let mut fields = data.split_whitespace();
        Some([fields.next()?.parse().ok()?, fields.nth(7)?.parse().ok()?])
    })
}

fn rate(bytes: u64, seconds: f64) -> String {
    let mbps = bytes as f64 * 8. / 1_000_000. / seconds;
    if mbps < 1. {
        format!("{:.0} kbps", mbps * 1000.)
    } else {
        format!("{mbps:.1} Mbps")
    }
}

pub(super) fn ping() -> Option<String> {
    let out = Command::new("ping")
        .env("LC_ALL", "C")
        .args(["-n", "-c", "1", "-W", "0.7", "-w", "1", "1.1.1.1"])
        .output()
        .ok()?;
    let text = std::str::from_utf8(&out.stdout).ok()?;
    let ms = text
        .split_once("time=")?
        .1
        .split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()?;
    Some(format!("{ms:.0} ms"))
}

// These transfers run only after an explicit button press. The upload is
// synthetic, and curl reads no user configuration, credentials or local files.
fn transfer(base: &str, upload: bool, bytes: usize) -> Option<String> {
    use std::{io::Write, process::Stdio};
    let mut cmd = Command::new("curl");
    cmd.env("LC_ALL", "C")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--connect-timeout",
            "5",
            "--max-time",
            "20",
            "--max-filesize",
            &bytes.to_string(),
            "-o",
            "/dev/null",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if upload {
        cmd.args([
            "--data-binary",
            "@-",
            "-H",
            "Content-Type: application/octet-stream",
            "-w",
            "%{size_upload} %{speed_upload}",
            &format!("{base}/__up"),
        ])
        .stdin(Stdio::piped());
    } else {
        cmd.args([
            "-w",
            "%{size_download} %{speed_download}",
            &format!("{base}/__down?bytes={bytes}"),
        ]);
    }
    let mut child = cmd.spawn().ok()?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(&vec![0; bytes]);
    }
    let output = child.wait_with_output().ok()?;
    let text = std::str::from_utf8(&output.stdout).ok()?;
    let (size, bps) = text.split_once(' ')?;
    if !output.status.success() || size.parse::<usize>().ok()? != bytes {
        return None;
    }
    Some(rate(bps.parse().ok()?, 1.))
}

pub fn speed_test() -> [String; 3] {
    let base = "https://speed.cloudflare.com";
    let latency = ping();
    let down = transfer(base, false, 8_000_000);
    let up = transfer(base, true, 2_000_000);
    [down, up, latency].map(|v| v.unwrap_or_else(|| "—".into()))
}

#[test]
fn network_manual_speed_transfers_use_only_synthetic_bytes() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for upload in [false, true] {
            let (mut client, _) = listener.accept().unwrap();
            let mut headers = Vec::new();
            while !headers.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                client.read_exact(&mut byte).unwrap();
                headers.push(byte[0]);
            }
            if upload {
                assert!(headers.starts_with(b"POST /__up "));
                let mut body = [1; 4096];
                client.read_exact(&mut body).unwrap();
                assert!(body.iter().all(|v| *v == 0));
            } else {
                assert!(headers.starts_with(b"GET /__down?bytes=4096 "));
            }
            let size = if upload { 0 } else { 4096 };
            write!(client, "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n").unwrap();
            client.write_all(&vec![0; size]).unwrap();
        }
    });
    for upload in [false, true] {
        assert!(transfer(&base, upload, 4096).is_some());
    }
    server.join().unwrap();
}

impl Traffic {
    fn rates(&mut self, name: &str, data: [u64; 2], now: Instant) -> [String; 2] {
        let last = self.previous.replace((name.to_owned(), data, now));
        if let Some((device, old, time)) = last {
            let dt = now.duration_since(time).as_secs_f64();
            if name == device && (0.1..=4.).contains(&dt) && data[0] >= old[0] && data[1] >= old[1]
            {
                return [rate(data[0] - old[0], dt), rate(data[1] - old[1], dt)];
            }
        }
        ["—".into(), "—".into()]
    }

    pub fn sample(&mut self) -> Option<[String; 4]> {
        let routes = fs::read_to_string("/proc/net/route").ok()?;
        let name = interface(&routes)?;
        let data = counters(&fs::read_to_string("/proc/net/dev").ok()?, name)?;
        let [down, up] = self.rates(name, data, Instant::now());
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        // UDP connect selects a local address without sending a datagram.
        socket.connect("1.1.1.1:53").ok()?;
        let address = format!("{name}  ·  {}", socket.local_addr().ok()?.ip());
        Some([down, up, "—".into(), address])
    }
}

#[test]
fn network_counters_follow_default_route_and_reset_on_change() {
    let routes = "wlan0 00000000 0 0003 0 0 600 00000000\neth0 00000000 0 0003 0 0 100 00000000";
    assert_eq!(interface(routes), Some("eth0"));
    assert_eq!(
        counters("lo: 44\n eth0: 160 1 2 3 4 5 6 7 420 9", "eth0"),
        Some([160, 420])
    );
    let mut t = Traffic::default();
    let now = Instant::now();
    assert_eq!(t.rates("eth0", [100, 10], now), ["—", "—"]);
    assert_eq!(
        t.rates(
            "eth0",
            [1_000_100, 100_010],
            now + std::time::Duration::from_secs(2)
        ),
        ["4.0 Mbps", "400 kbps"]
    );
    assert_eq!(
        t.rates("wlan0", [10, 20], now + std::time::Duration::from_secs(3)),
        ["—", "—"]
    );
}
