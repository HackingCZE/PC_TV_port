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

fn ping() -> Option<String> {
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
        Some([down, up, ping().unwrap_or_else(|| "—".into()), address])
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
