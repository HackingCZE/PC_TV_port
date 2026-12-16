//! Windows companion for WSL NAT. HTTPS passthrough or explicitly configured local HTTP.
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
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

fn start_http(ip: Ipv4Addr, target: SocketAddrV4, name: &str) -> io::Result<Child> {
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
        .env("PCTV_HOST", format!("{name}.local"))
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
    let name = args.next().ok_or("Missing host name")?;
    let (ip, mask) = home_interface()?;
    let subnet = move |addr: Ipv4Addr| u32::from(addr) & u32::from(mask);
    if !target.ip().is_private()
        || subnet(*target.ip()) == subnet(ip)
        || target.port() < 1024
        || !(1..=20).contains(&name.len())
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("Invalid PC TV endpoint".into());
    }
    let http = args.next().is_some_and(|mode| mode == "http");
    let (listener, relay) = if http {
        if mask != Ipv4Addr::new(255, 255, 255, 0)
            || args.next().as_deref() != Some(&ip.to_string())
        {
            return Err("HTTP requires the configured private /24 LAN address".into());
        }
        (None, Some(start_http(ip, target, &name)?))
    } else {
        (Some(TcpListener::bind((ip, 443))?), None)
    };
    let mdns = ServiceDaemon::new().ok();
    let advertised = mdns.as_ref().is_some_and(|daemon| {
        daemon.disable_interface(IfKind::All).is_ok()
            && daemon.enable_interface(IfKind::Addr(ip.into())).is_ok()
            && ServiceInfo::new(
                if http {
                    "_http._tcp.local."
                } else {
                    "_https._tcp.local."
                },
                &name,
                &format!("{name}.local."),
                IpAddr::V4(ip),
                if http { 80 } else { 443 },
                None,
            )
            .and_then(|info| daemon.register(info))
            .is_ok()
    });
    println!("{ip} {advertised}");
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
    let _ = io::stdin().read_line(&mut String::new());
    if let Some(mut relay) = relay {
        let _ = relay.kill();
        let _ = relay.wait();
    }
    if let Some(daemon) = mdns {
        let _ = daemon.shutdown();
    }
    Ok(())
}
