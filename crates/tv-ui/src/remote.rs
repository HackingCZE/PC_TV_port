//! The listener is started only from Pair phone. No requests are forwarded to a shell.
use crate::{MenuWindow, Page, Ui, chrome::PopupPolicy, t};
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use slint::{
    ComponentHandle,
    platform::{Key, WindowEvent},
};
use std::{
    io::{BufRead, BufReader, Read},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response};

mod pointer;

pub const LIFETIME: u64 = 120;

struct Code {
    pin: String,
    issued: Instant,
    attempts: u8,
}

#[derive(Default)]
pub struct Access {
    popups: PopupPolicy,
    windows_http: bool,
    code: Option<Code>,
    phones: Vec<(String, String)>,
    pub host: String,
    language: usize,
}

impl Access {
    pub fn issue(&mut self) -> Option<String> {
        if self.cooldown() > 0 {
            return None;
        }
        let pin = loop {
            let digits = format!("{:04}", getrandom::u32().ok()? % 10000);
            if self.code.as_ref().is_none_or(|old| old.pin != digits) {
                break digits;
            }
        };
        self.code = Some(Code {
            pin: pin.clone(),
            issued: Instant::now(),
            attempts: 5,
        });
        self.language = crate::i18n::current();
        Some(pin)
    }
    // A consumed, cancelled or locked PIN must never restart pairing on a timer.
    pub fn renew_expired(&mut self) -> Option<String> {
        if self.code.as_ref()?.attempts == 0 || self.remaining() > 0 {
            return None;
        }
        self.issue()
    }

    pub fn cooldown(&self) -> i32 {
        self.code.as_ref().map_or(0, |c| {
            20u64.saturating_sub(c.issued.elapsed().as_secs()) as i32
        })
    }
    pub fn locked(&self) -> bool {
        self.code.as_ref().is_some_and(|c| c.attempts == 0)
    }
    pub fn remaining(&self) -> i32 {
        self.code
            .as_ref()
            .filter(|c| c.attempts > 0)
            .map_or(0, |c| {
                LIFETIME.saturating_sub(c.issued.elapsed().as_secs()) as i32
            })
    }
    pub fn cancel(&mut self) {
        self.code = None;
    }
    pub fn names(&self) -> Vec<slint::SharedString> {
        self.phones.iter().map(|(_, n)| n.as_str().into()).collect()
    }
    pub fn remove(&mut self, i: usize) {
        if i < self.phones.len() {
            self.phones.remove(i);
        }
    }
    fn pair(&mut self, pin: &str, name: String) -> Result<String, u16> {
        if self.remaining() == 0 {
            return Err(429);
        }
        let code = self.code.as_mut().unwrap();
        if code.pin != pin {
            code.attempts -= 1;
            return Err(if code.attempts == 0 { 429 } else { 403 });
        }
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| 503u16)?;
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        self.phones.push((token.clone(), name));
        self.cancel();
        Ok(token)
    }
    fn authorized(&self, cookie: &str, port: u16) -> bool {
        let prefix = format!("pctv_{port}=");
        cookie
            .split(';')
            .filter_map(|s| s.trim().strip_prefix(&prefix))
            .any(|v| self.phones.iter().any(|(token, _)| token == v))
    }
}

// The WSL parent owns the helper for the lifetime of the remote.
struct Bridge {
    child: Child,
    named: bool,
}
impl Drop for Bridge {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

fn authority(host: &str, port: u16) -> String {
    if matches!(port, 443 | 80) {
        host.into()
    } else {
        format!("{host}:{port}")
    }
}

pub struct Remote {
    pub addr: SocketAddrV4,
    pub access: Arc<Mutex<Access>>,
    mdns: Option<ServiceDaemon>,
    bridge: Option<Bridge>,
    worker: Option<std::thread::JoinHandle<()>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}
impl Drop for Remote {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        self.bridge.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Some(d) = &self.mdns {
            let _ = d.shutdown();
        }
    }
}

fn lan(loopback: bool) -> Option<(Ipv4Addr, Ipv4Addr)> {
    if loopback {
        return Some((Ipv4Addr::LOCALHOST, Ipv4Addr::new(255, 0, 0, 0)));
    }
    let route = UdpSocket::bind("0.0.0.0:0").ok().and_then(|s| {
        s.connect("192.0.2.1:9").ok()?;
        Some(s.local_addr().ok()?.ip())
    });
    if_addrs::get_if_addrs()
        .ok()?
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) if a.ip.is_private() => Some((a.ip, a.netmask)),
            _ => None,
        })
        .max_by_key(|(ip, _)| Some(std::net::IpAddr::V4(*ip)) == route)
}

impl Remote {
    pub fn start(window: &MenuWindow, popups: PopupPolicy) -> Option<Self> {
        Self::listen(window, popups, cfg!(test))
            .map_err(|e| eprintln!("Phone listener: {e}"))
            .ok()
    }

    pub fn on_windows_http(&self) -> bool {
        self.bridge.is_some() && self.addr.port() == 80
    }

    pub fn ip_authority(&self) -> String {
        authority(&self.addr.ip().to_string(), self.addr.port())
    }

    fn listen(
        window: &MenuWindow,
        popups: PopupPolicy,
        loopback: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (ip, mask) = lan(loopback).ok_or("no local IPv4 network")?;
        let name = window.global::<Ui>().get_host_name();
        let installed = !loopback && std::env::var("PC_TV_LAN_HTTP").as_deref() == Ok("1");
        let wsl = !loopback && !installed && window.global::<crate::Net>().get_host();
        // HTTP is an explicit per-installation choice tied to one trusted WSL host address.
        let http_ip = if wsl {
            let path = crate::config_dir()
                .ok_or("missing configuration directory")?
                .join("phone-http-ip");
            match std::fs::read_to_string(path) {
                Ok(ip) => Some(ip.trim().parse::<Ipv4Addr>()?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            }
        } else {
            None
        };
        let port = if loopback {
            0
        } else if installed {
            // The dedicated image maps LAN port 80 to this unprivileged listener.
            18084
        } else {
            std::env::var("PC_TV_PHONE_PORT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(if wsl { 0 } else { 8443 })
        };
        let listener = TcpListener::bind((ip, port))?;
        let internal = listener.local_addr()?;
        let mut addr = SocketAddrV4::new(ip, if installed { 80 } else { internal.port() });
        let mut bridge = None;
        if wsl {
            let path =
                std::env::var_os("PC_TV_LAN_HELPER").ok_or("Start WSL with scripts/dev.sh")?;
            let mut command = Command::new(path);
            command.arg(addr.to_string()).arg(name.as_str());
            if let Some(ip) = http_ip {
                command.arg("http").arg(ip.to_string());
            }
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let mut reply = String::new();
            BufReader::new(child.stdout.take().unwrap()).read_line(&mut reply)?;
            let mut helper = Bridge {
                child,
                named: false,
            };
            let (lan_ip, named) = reply
                .trim()
                .split_once(' ')
                .ok_or("Windows could not start the LAN helper")?;
            addr = SocketAddrV4::new(lan_ip.parse()?, if http_ip.is_some() { 80 } else { 443 });
            helper.named = named == "true";
            bridge = Some(helper);
        }
        let tls = if loopback || installed || http_ip.is_some() {
            None
        } else {
            let dir = crate::config_dir().ok_or("missing configuration directory")?;
            let (identity, public) = crate::tls::identity(&dir, &name, *addr.ip())?;
            std::fs::write(dir.join("pc-tv-root.crt"), &public)?;
            if let Some(export) = std::env::var_os("PC_TV_CERT_EXPORT") {
                std::fs::write(export, public)?;
            }
            Some(identity)
        };
        let server = tiny_http::Server::from_listener(listener, tls).map_err(|e| e.to_string())?;
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = stop.clone();
        let access = Arc::new(Mutex::new(Access {
            popups,
            windows_http: http_ip.is_some(),
            ..Access::default()
        }));
        let weak = Arc::downgrade(&access);
        let menu = window.as_weak();
        let worker = std::thread::spawn(move || {
            while !stopping.load(std::sync::atomic::Ordering::Acquire) {
                let Ok(request) = server.recv_timeout(Duration::from_millis(100)) else {
                    break;
                };
                let Some(mut req) = request else { continue };
                let Some(state) = weak.upgrade() else { break };
                let mut reply = Reply::default();
                if let Some(client) = req.remote_addr().map(|a| a.ip()).and_then(|ip| match ip {
                    std::net::IpAddr::V4(v) => Some(v),
                    _ => None,
                }) && u32::from(client) & u32::from(mask) == u32::from(ip) & u32::from(mask)
                {
                    if req.url() == "/pointer/stream" {
                        pointer::upgrade(req, &state, &menu, addr, http_ip.map(|_| internal));
                        continue;
                    }
                    reply = handle(&mut req, &state, &menu, addr, client);
                }
                let mut response = Response::from_string(reply.body).with_status_code(reply.code);
                let mut policy = String::from(
                    "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'",
                );
                if req.method() == &Method::Get && reply.code == 200 {
                    // Host was validated by handle. Some browsers require an explicit WS origin.
                    let protocol = if req.secure() { "wss" } else { "ws" };
                    policy.push_str(&format!(" {protocol}://{}", header(&req, "Host")));
                }
                policy.push_str("; frame-ancestors 'none'; base-uri 'none'; form-action 'none'");
                for (key, value) in [
                    ("Content-Type", "text/html; charset=utf-8"),
                    ("Cache-Control", "no-store"),
                    ("X-Frame-Options", "DENY"),
                    ("Referrer-Policy", "no-referrer"),
                    ("Content-Security-Policy", policy.as_str()),
                ] {
                    response.add_header(Header::from_bytes(key, value).unwrap());
                }
                if let Some(cookie) = reply.cookie {
                    response.add_header(Header::from_bytes("Set-Cookie", cookie).unwrap());
                }
                let _ = req.respond(response);
            }
        });
        Ok(Self {
            addr,
            bridge,
            stop,
            worker: Some(worker),
            access,
            mdns: None,
        })
    }

    pub fn advertise(&mut self, name: &str) -> bool {
        let host = authority(&format!("{name}.local"), self.addr.port());
        let mut access = self.access.lock().unwrap();
        if access.host == host && self.mdns.is_some() {
            return true;
        }
        access.host = host;
        drop(access);
        if let Some(helper) = &self.bridge {
            return helper.named;
        }
        if let Some(d) = self.mdns.take() {
            let _ = d.shutdown();
        }
        if self.addr.ip().is_loopback() {
            return true;
        }
        let Ok(d) = ServiceDaemon::new() else {
            return false;
        };
        let ip = std::net::IpAddr::V4(*self.addr.ip());
        let ok = d.disable_interface(IfKind::All).is_ok()
            && d.enable_interface(IfKind::Addr(ip)).is_ok()
            && ServiceInfo::new(
                if self.addr.port() == 80 {
                    "_http._tcp.local."
                } else {
                    "_https._tcp.local."
                },
                name,
                &format!("{name}.local."),
                ip,
                self.addr.port(),
                None,
            )
            .and_then(|service| d.register(service))
            .is_ok();
        if ok {
            self.mdns = Some(d);
        } else {
            let _ = d.shutdown();
        }
        ok
    }
}

struct Reply {
    code: u16,
    body: String,
    cookie: Option<String>,
}
impl Default for Reply {
    fn default() -> Self {
        Self {
            code: 403,
            body: String::new(),
            cookie: None,
        }
    }
}

fn header<'a>(req: &'a Request, name: &'static str) -> &'a str {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map_or("", |h| h.value.as_str())
}

fn page() -> String {
    let mut html = String::new();
    let mut rest = include_str!("phone.html");
    while let Some((before, next)) = rest.split_once("{{") {
        html.push_str(before);
        let Some((id, after)) = next.split_once("}}") else {
            return html;
        };
        html.push_str(
            &t(id)
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
                .replace('\'', "&#39;"),
        );
        rest = after;
    }
    html.push_str(rest);
    html
}

fn handle(
    req: &mut Request,
    state: &Mutex<Access>,
    menu: &slint::Weak<MenuWindow>,
    addr: SocketAddrV4,
    client: Ipv4Addr,
) -> Reply {
    let mut reply = Reply::default();
    let mut access = state.lock().unwrap();
    let mode = |access: &Access| {
        if access.popups.blocked() {
            "block"
        } else {
            "ask"
        }
    };
    let host = header(req, "Host");
    if (host != access.host && host != authority(&addr.ip().to_string(), addr.port()))
        || host.is_empty()
    {
        return reply;
    }
    let origin = header(req, "Origin");
    let scheme = if req.secure() { "https" } else { "http" };
    if !origin.is_empty() && origin != format!("{scheme}://{host}") {
        return reply;
    }
    if req.method() == &Method::Get && req.url() == "/" {
        crate::i18n::use_language(access.language);
        reply.code = 200;
        reply.body = page();
        return reply;
    }
    if req.method() != &Method::Post {
        return reply;
    }
    let value = header(req, "X-PC-TV");
    if req.url() == "/pair" {
        match access.pair(value, client.to_string()) {
            Ok(token) => {
                reply.code = 200;
                reply.body = mode(&access).into();
                let scope = if req.secure() {
                    "Path=/; Secure"
                } else if access.windows_http && host != "pctv.local" {
                    "Path=/pc-tv/"
                } else {
                    "Path=/"
                };
                reply.cookie = Some(format!(
                    "pctv_{}={token}; {scope}; HttpOnly; SameSite=Strict",
                    addr.port()
                ));
                let names: Vec<String> = access.phones.iter().map(|(_, n)| n.clone()).collect();
                let _ = menu.upgrade_in_event_loop(move |window| {
                    let ui = window.global::<Ui>();
                    ui.set_phones(slint::ModelRc::from(
                        names
                            .iter()
                            .map(|n| n.as_str().into())
                            .collect::<Vec<slint::SharedString>>()
                            .as_slice(),
                    ));
                    if matches!(ui.get_page(), Page::Pairing | Page::PhoneEdit) {
                        ui.set_section(4);
                        crate::navigation::go(&ui, Page::Settings, 10);
                    }
                    window.set_message(t("paired").into());
                });
            }
            Err(code) => reply.code = code,
        }
        return reply;
    }
    if value != "remote" || !access.authorized(header(req, "Cookie"), addr.port()) {
        return reply;
    }
    if matches!(req.url(), "/status" | "/popups/ask" | "/popups/block") {
        if req.url() != "/status" {
            access.popups.set_blocked(req.url() == "/popups/block");
        }
        reply.code = 200;
        reply.body = mode(&access).into();
        return reply;
    }
    drop(access);
    let url = req.url().to_owned();
    let mut text = String::new();
    if url == "/text"
        && (req.as_reader().take(513).read_to_string(&mut text).is_err()
            || text.len() > 512
            || text
                .chars()
                .any(|c| c.is_control() || ('\u{e000}'..='\u{f8ff}').contains(&c)))
    {
        return reply;
    }
    if menu
        .upgrade_in_event_loop(move |menu| input(&menu, &url, &text))
        .is_ok()
    {
        reply.code = 200;
    }
    reply
}

fn input(menu: &MenuWindow, url: &str, text: &str) {
    let ui = menu.global::<Ui>();
    let waking = ui.get_asleep() || ui.get_countdown() > 0;
    ui.invoke_activity();
    if waking || matches!(ui.get_page(), Page::Pairing | Page::PhoneEdit) {
        return;
    }
    let window = menu.window();
    let key = |s: slint::SharedString| {
        window.dispatch_event(WindowEvent::KeyPressed { text: s.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text: s });
    };
    if url == "/text" {
        for c in text.chars() {
            key(c.to_string().into());
        }
    } else if let Some(name) = url.strip_prefix("/key/") {
        key(match name {
            "up" => Key::UpArrow,
            "down" => Key::DownArrow,
            "left" => Key::LeftArrow,
            "right" => Key::RightArrow,
            "ok" => Key::Return,
            "home" => Key::Home,
            "back" => Key::Escape,
            "delete" => Key::Backspace,
            _ => return,
        }
        .into());
    } else if let Some(action) = url.strip_prefix("/pointer/") {
        if let Some(event) = pointer::Event::query(action) {
            event.dispatch(menu);
        }
    }
}

#[test]
fn phone_code_expiry_cooldown_and_revocation() {
    let mut a = Access::default();
    let first = a.issue().unwrap();
    assert_eq!(first.len(), 4);
    assert!(first.bytes().all(|b| b.is_ascii_digit()));
    assert!(a.issue().is_none());
    assert!(a.renew_expired().is_none());
    a.code.as_mut().unwrap().issued -= Duration::from_secs(LIFETIME);
    assert!(a.pair(&first, "".into()).is_err());
    let next = a.renew_expired().unwrap();
    assert_ne!(first, next);
    assert_eq!(a.remaining(), LIFETIME as i32);
    assert_eq!(a.cooldown(), 20);
    assert!(a.renew_expired().is_none());
    assert_eq!(a.pair(&first, "".into()), Err(403));
    for _ in 0..3 {
        assert_eq!(a.pair("bad", "".into()), Err(403));
    }
    assert_eq!(a.pair("bad", "".into()), Err(429));
    a.code.as_mut().unwrap().issued -= Duration::from_secs(LIFETIME);
    assert!(a.renew_expired().is_none());
    assert!(a.pair(&next, "".into()).is_err());
    let pin = a.issue().unwrap();
    let token = a.pair(&pin, "test".into()).unwrap();
    assert!(a.renew_expired().is_none());
    assert!(a.pair(&pin, "test".into()).is_err());
    let cookie = format!("pctv_8080={token}");
    assert!(a.authorized(&cookie, 8080));
    a.remove(0);
    assert!(!a.authorized(&cookie, 8080));
    a.issue().unwrap();
    a.cancel();
    assert!(a.renew_expired().is_none());
}

#[test]
#[ignore = "Requires the reserved Windows HTTP paths, WSLg, node.exe, Chrome and Playwright"]
fn phone_touchpad_lan() {
    use std::io::Write;
    assert!(std::env::var_os("PC_TV_LAN_HELPER").is_some());
    let menu = crate::dashboard(false).unwrap();
    menu.show().unwrap();
    let mut remote = Remote::listen(&menu, PopupPolicy::default(), false).unwrap();
    assert!(remote.on_windows_http() && remote.advertise("pctv"));
    let pin = remote.access.lock().unwrap().issue().unwrap();
    let mut browser = Command::new("node.exe")
        .arg("tests/phone-touch.cjs")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    browser
        .stdin
        .take()
        .unwrap()
        .write_all(pin.as_bytes())
        .unwrap();
    let worker = std::thread::spawn(move || {
        let start = Instant::now();
        let ok = loop {
            if let Some(result) = browser.try_wait().unwrap() {
                break result.success();
            }
            if start.elapsed() > Duration::from_secs(30) {
                let _ = browser.kill();
                let _ = browser.wait();
                break false;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        slint::quit_event_loop().unwrap();
        ok
    });
    slint::run_event_loop().unwrap();
    assert!(worker.join().unwrap());
    let ui = menu.global::<Ui>();
    let size = menu
        .window()
        .size()
        .to_logical(menu.window().scale_factor());
    assert!(((ui.get_cursor_x() - 0.5) * size.width - 172.).abs() < 2.);
    assert!(((ui.get_cursor_y() - 0.5) * size.height + 88.).abs() < 2.);
}
