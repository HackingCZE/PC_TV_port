//! Windows companion for WSL NAT. HTTPS passthrough or explicitly configured local HTTP.
use std::io::{self, BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::{thread, time::Duration};

fn home_interface() -> io::Result<(Ipv4Addr, Ipv4Addr)> {
    let route = UdpSocket::bind("0.0.0.0:0")?;
    route.connect("192.0.2.1:9")?;
    let local = route.local_addr()?.ip();
    if_addrs::get_if_addrs()?
        .into_iter()
        .find_map(|iface| match iface.addr {
            if_addrs::IfAddr::V4(a) if a.ip.is_private() && IpAddr::V4(a.ip) == local => {
                Some((a.ip, a.netmask))
            }
            _ => None,
        })
        .ok_or_else(|| io::Error::other("No private IPv4 LAN route"))
}

fn copy_tls(phone: TcpStream, target: SocketAddrV4) -> io::Result<()> {
    let server = TcpStream::connect_timeout(&target.into(), Duration::from_secs(3))?;
    for socket in [&phone, &server] {
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(Duration::from_secs(60)))?;
        socket.set_write_timeout(Some(Duration::from_secs(10)))?;
    }
    thread::scope(|s| {
        s.spawn(|| {
            let _ = io::copy(&mut &phone, &mut &server);
            let _ = server.shutdown(Shutdown::Write);
        });
        let _ = io::copy(&mut &server, &mut &phone);
        let _ = phone.shutdown(Shutdown::Both);
    });
    Ok(())
}

// A bare IP keeps older, per-address reservations pinned. A /24 opts in to DHCP.
fn http_scope(ip: Ipv4Addr, mask: Ipv4Addr, allowed: &str) -> io::Result<bool> {
    let [a, b, c, _] = ip.octets();
    let dynamic = allowed == format!("{a}.{b}.{c}.0/24");
    if !ip.is_private()
        || mask != Ipv4Addr::new(255, 255, 255, 0)
        || (!dynamic && allowed != ip.to_string())
    {
        return Err(io::Error::other("Outside the trusted PC TV LAN"));
    }
    Ok(dynamic)
}

fn start_http(ip: Ipv4Addr, target: SocketAddrV4, dynamic: bool) -> io::Result<Child> {
    let mut relay = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            concat!(
                "Add-Type -TypeDefinition @'\n",
                include_str!("pad.cs"),
                "\n'@ -ErrorAction Stop\n",
                include_str!("http.ps1")
            ),
        ])
        .env("PCTV_OWNER", std::process::id().to_string())
        .env("PCTV_LAN", ip.to_string())
        .env("PCTV_DYNAMIC", if dynamic { "1" } else { "0" })
        .env("PCTV_TARGET", target.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut result = String::new();
    BufReader::new(relay.stdout.take().unwrap()).read_line(&mut result)?;
    if result.trim() != "ready" {
        let _ = relay.kill();
        let _ = relay.wait();
        return Err(io::Error::other(
            "Check the Windows HTTP URL reservation for /pc-tv/",
        ));
    }
    Ok(relay)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let target: SocketAddrV4 = args.next().ok_or("Missing WSL endpoint")?.parse()?;
    let (ip, mask) = home_interface()?;
    let subnet = move |addr: Ipv4Addr| u32::from(addr) & u32::from(mask);
    if !target.ip().is_private() || subnet(*target.ip()) == subnet(ip) || target.port() < 1024 {
        return Err("Invalid PC TV endpoint".into());
    }
    let http = args.next().is_some_and(|mode| mode == "http");
    let (listener, relay) = if http {
        let allowed = args.next().ok_or("Missing trusted PC TV LAN")?;
        let dynamic = http_scope(ip, mask, &allowed)?;
        (None, Some(start_http(ip, target, dynamic)?))
    } else {
        (Some(TcpListener::bind((ip, 443))?), None)
    };
    println!("{ip}");
    io::stdout().flush()?;
    if let Some(listener) = listener {
        thread::spawn(move || {
            let active = Arc::new(AtomicUsize::new(0));
            for phone in listener.incoming().flatten() {
                let Ok(IpAddr::V4(peer)) = phone.peer_addr().map(|a| a.ip()) else {
                    continue;
                };
                if subnet(peer) != subnet(ip) || active.load(Ordering::Relaxed) >= 32 {
                    continue;
                }
                let n = active.clone();
                n.fetch_add(1, Ordering::Relaxed);
                thread::spawn(move || {
                    let _ = copy_tls(phone, target);
                    n.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });
    }
    // The WSL parent owns the only writer. End the listener when it goes away.
    let (closed, parent) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let _ = io::stdin().read_line(&mut String::new());
        let _ = closed.send(());
    });
    let mut relay = relay;
    while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
        parent.recv_timeout(Duration::from_secs(2))
    {
        // Exit so WSL can revoke the old sessions and bind a fresh endpoint.
        if home_interface().ok() != Some((ip, mask))
            || relay
                .as_mut()
                .is_some_and(|p| !matches!(p.try_wait(), Ok(None)))
        {
            break;
        }
    }
    if let Some(mut relay) = relay {
        let _ = relay.kill();
        let _ = relay.wait();
    }
    Ok(())
}

#[test]
fn http_tracks_dhcp_only_on_the_trusted_lan() {
    let mask = Ipv4Addr::new(255, 255, 255, 0);
    let ip = Ipv4Addr::new(192, 168, 1, 101);
    assert!(!http_scope(ip, mask, "192.168.1.101").unwrap());
    assert!(http_scope(ip, mask, "192.168.1.111").is_err());
    for last in [101, 111] {
        assert!(http_scope(Ipv4Addr::new(192, 168, 1, last), mask, "192.168.1.0/24").unwrap());
    }
    assert!(http_scope(ip, mask, "192.168.2.0/24").is_err());
    assert!(http_scope(ip, mask, "192.168.1.0/16").is_err());
    assert!(http_scope(ip, Ipv4Addr::new(255, 255, 0, 0), "192.168.1.0/24").is_err());
    assert!(http_scope(Ipv4Addr::new(192, 0, 2, 1), mask, "192.0.2.0/24").is_err());
}
