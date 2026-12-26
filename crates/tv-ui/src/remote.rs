//! The listener runs while a phone is paired or being paired. No requests are
//! forwarded to a shell.
use crate::{MenuWindow, Page, Section, Ui, chrome::PopupPolicy, t};
use slint::{
    ComponentHandle,
    platform::{Key, WindowEvent},
};
use std::{
    io::{BufRead, BufReader, Read},
    net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream, UdpSocket},
    os::fd::OwnedFd,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response};

mod pointer;
mod live;
mod recovery;
mod sessions;
mod taps;
use recovery::Phone;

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
    phones: Vec<Phone>,
    listener: Option<sessions::ListenerId>,
    endpoint: Option<Ipv4Addr>,
    // The folder that keeps the phones, see `restore`.
    store: Option<std::path::PathBuf>,
    language: usize,
}

impl Access {
    pub fn new(popups: PopupPolicy) -> Self {
        Self {
            popups,
            ..Self::default()
        }
    }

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
    pub fn count(&self) -> usize {
        self.phones.len()
    }
    pub fn names(&self) -> Vec<slint::SharedString> {
        self.phones
            .iter()
            .map(|phone| phone.name.as_str().into())
            .collect()
    }
    pub fn connected(&self) -> usize {
        let now = chrono::Local::now().timestamp();
        self.phones.iter().filter(|p| p.here(now)).count()
    }
    pub fn presence(&self, twelve_hour: bool) -> Vec<slint::SharedString> {
        let now = chrono::Local::now();
        self.phones.iter().map(|phone| {
            let seen = phone.last_seen.get();
            if phone.here(now.timestamp()) {
                return t("connected").into();
            }
            let Some(date) = chrono::DateTime::from_timestamp(seen, 0) else {
                return "—".into();
            };
            let date = date.with_timezone(&chrono::Local);
            let mut time = crate::time_text(date.time(), twelve_hour);
            if date.date_naive() != now.date_naive() {
                time = format!("{} {time}", date.date_naive());
            }
            t("phone.last_seen").replace("{time}", &time).into()
        }).collect()
    }
    pub fn remove(&mut self, i: usize) {
        if i < self.phones.len() {
            live::release(&self.phones.remove(i).token);
            self.save();
        }
    }
    fn pair(&mut self, pin: &str, name: String) -> Result<String, u16> {
        if self.phones.len() >= 100 {
            return Err(429);
        }
        if self.remaining() == 0 {
            return Err(429);
        }
        let code = self.code.as_mut().unwrap();
        if code.pin != pin {
            code.attempts -= 1;
            return Err(if code.attempts == 0 { 429 } else { 403 });
        }
        let phone = Phone::new(name, self.endpoint)?;
        let token = phone.token.clone();
        self.phones.push(phone);
        self.save();
        self.cancel();
        Ok(token)
    }
    fn authorized(&self, cookie: &str, port: u16) -> bool {
        self.paired(cookie, port).is_some()
    }
    fn paired(&self, cookie: &str, port: u16) -> Option<&Phone> {
        let prefix = format!("pctv_{port}=");
        cookie
            .split(';')
            .filter_map(|s| s.trim().strip_prefix(&prefix))
            .find_map(|v| self.phones.iter().find(|p| !v.is_empty() && p.token == v))
            .inspect(|phone| phone.last_seen.set(chrono::Local::now().timestamp()))
    }
}

// The WSL parent owns the helper for the lifetime of the remote.
struct Bridge {
    child: Child,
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

/// The name that avahi answers to in the local network: `pctv.local`, as the
/// installer names the machine `pctv`.
fn local_name(hostname: &str) -> Option<String> {
    let label = hostname.trim().split('.').next()?;
    let plain = label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    // Browsers send it in lower case.
    (plain && !label.is_empty()).then(|| label.to_ascii_lowercase() + ".local")
}

/// Whether the Host header is the address or, on the installed system, `name`.
/// Any other name could belong to a website that points it at this address to
/// get past the browser's origin checks (DNS rebinding). No website can own
/// one that ends in `.local`.
fn known(host: &str, addr: SocketAddrV4, name: Option<&str>) -> bool {
    host == authority(&addr.ip().to_string(), addr.port()) || name == Some(host)
}

pub struct Remote {
    pub addr: SocketAddrV4,
    name: Option<String>,
    pub access: Arc<Mutex<Access>>,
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

/// Ends a listener that another thread still accepts on, and frees its port.
/// tiny_http does this by connecting to itself, which fails once the address is
/// gone, as in sleep. The port then stayed taken after waking.
fn release(listener: TcpListener) {
    let _ = TcpStream::from(OwnedFd::from(listener)).shutdown(Shutdown::Both);
}

impl Remote {
    pub fn start(
        window: &MenuWindow,
        access: Arc<Mutex<Access>>,
    ) -> std::thread::JoinHandle<Option<Self>> {
        let host = window.global::<crate::Net>().get_host();
        let menu = window.as_weak();
        std::thread::spawn(move || {
            Self::listen(menu, host, access, lan(cfg!(test))?)
                .map_err(|e| eprintln!("Phone listener: {e}"))
                .ok()
        })
    }

    pub fn online(&mut self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
            && self
                .bridge
                .as_mut()
                .is_none_or(|b| matches!(b.child.try_wait(), Ok(None)))
    }

    pub fn on_windows_http(&self) -> bool {
        self.bridge.is_some() && self.addr.port() == 80
    }

    pub fn url(&self) -> String {
        let ip = authority(&self.addr.ip().to_string(), self.addr.port());
        if self.on_windows_http() {
            format!("http://{ip}/pc-tv/")
        } else if self.addr.port() == 80 || self.addr.ip().is_loopback() {
            format!("http://{ip}/")
        } else {
            format!("https://{ip}/")
        }
    }

    /// The address by name, shown beside `url` where avahi runs.
    pub fn named_url(&self) -> Option<String> {
        let name = self.name.as_ref()?;
        std::path::Path::new("/run/avahi-daemon/socket")
            .exists()
            .then(|| format!("http://{name}/"))
    }

    pub(super) fn listen(
        menu: slint::Weak<MenuWindow>,
        host: bool,
        access: Arc<Mutex<Access>>,
        (ip, mask): (Ipv4Addr, Ipv4Addr),
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let loopback = ip.is_loopback();
        let installed = !loopback && std::env::var("PC_TV_LAN_HTTP").as_deref() == Ok("1");
        let wsl = !loopback && !installed && host;
        // The helper verifies the private IPv4 address or explicitly trusted DHCP subnet.
        let http_scope = if wsl {
            let path = crate::config_dir()
                .ok_or("missing configuration directory")?
                .join("phone-http-ip");
            match std::fs::read_to_string(path) {
                Ok(scope) => Some(scope.trim().to_owned()),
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
        // HTTPS has a certificate for the address alone, and avahi is only in the image.
        let name = std::fs::read_to_string("/proc/sys/kernel/hostname")
            .ok()
            .filter(|_| installed)
            .and_then(|hostname| local_name(&hostname));
        let host_name = name.clone();
        let mut bridge = None;
        if wsl {
            let path =
                std::env::var_os("PC_TV_LAN_HELPER").ok_or("Start WSL with scripts/dev.sh")?;
            let mut command = Command::new(path);
            command.arg(addr.to_string());
            if let Some(scope) = &http_scope {
                command.arg("http").arg(scope);
            }
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let mut reply = String::new();
            BufReader::new(child.stdout.take().unwrap()).read_line(&mut reply)?;
            bridge = Some(Bridge { child });
            if reply.trim().is_empty() {
                return Err("Windows LAN helper stopped. Check the Ethernet or Wi-Fi IP and HTTP path reservation.".into());
            }
            addr = SocketAddrV4::new(
                reply.trim().parse()?,
                if http_scope.is_some() { 80 } else { 443 },
            );
        }
        let tls = if loopback || installed || http_scope.is_some() {
            None
        } else {
            let dir = crate::config_dir().ok_or("missing configuration directory")?;
            let (identity, public) = crate::tls::identity(&dir, *addr.ip())?;
            std::fs::write(dir.join("pc-tv-root.crt"), &public)?;
            if let Some(export) = std::env::var_os("PC_TV_CERT_EXPORT") {
                std::fs::write(export, public)?;
            }
            Some(identity)
        };
        let port = listener.try_clone()?;
        let server = tiny_http::Server::from_listener(listener, tls).map_err(|e| e.to_string())?;
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = stop.clone();
        let dynamic = http_scope.as_ref().is_some_and(|s| s.ends_with("/24"))
            || (installed && mask == Ipv4Addr::new(255, 255, 255, 0));
        {
            let mut state = access.lock().unwrap();
            state.listen_at(addr, http_scope.is_some(), dynamic);
        }
        let weak = Arc::downgrade(&access);
        let worker = std::thread::spawn(move || {
            let mut checked = Instant::now();
            while !stopping.load(std::sync::atomic::Ordering::Acquire) {
                if checked.elapsed() >= Duration::from_secs(2) {
                    if lan(loopback) != Some((ip, mask)) {
                        break;
                    }
                    checked = Instant::now();
                }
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
                        pointer::upgrade(
                            req,
                            &state,
                            &menu,
                            addr,
                            name.as_deref(),
                            http_scope.as_ref().map(|_| internal),
                        );
                        continue;
                    }
                    reply = handle(&mut req, &state, &menu, addr, name.as_deref(), client);
                }
                let mut response = Response::from_string(reply.body).with_status_code(reply.code);
                if let Some(origin) = reply.allow_origin {
                    response.add_header(
                        Header::from_bytes("Access-Control-Allow-Origin", origin).unwrap(),
                    );
                }
                let mut policy = String::from(
                    "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'",
                );
                let page = req.method() == &Method::Get && req.url() == "/" && reply.code == 200;
                if page {
                    // Host was validated by handle. Some browsers require an explicit WS origin.
                    let protocol = if req.secure() { "wss" } else { "ws" };
                    policy.push_str(&format!(" {protocol}://{}", header(&req, "Host")));
                    if dynamic {
                        let path = if http_scope.is_some() {
                            "/pc-tv/find/"
                        } else {
                            "/find/"
                        };
                        policy.push_str(&format!(" http://*{path}"));
                    }
                }
                policy.push_str("; frame-ancestors 'none'; base-uri 'none'; form-action 'none'");
                for (key, value) in [
                    ("Content-Type", if page { "text/html; charset=utf-8" } else { "text/plain; charset=utf-8" }),
                    ("Cache-Control", "no-store"),
                    ("X-Frame-Options", "DENY"),
                    ("Referrer-Policy", "no-referrer"),
                    ("Content-Security-Policy", policy.as_str()),
                ] {
                    response.add_header(Header::from_bytes(key, value).unwrap());
                }
                // Every accepted request comes from a paired phone here.
                if req.method() == &Method::Post && reply.code == 200 {
                    let clock = taps::clock().to_string();
                    response.add_header(Header::from_bytes("X-PC-TV-Clock", clock).unwrap());
                }
                if !reply.cover.is_empty() {
                    response.add_header(Header::from_bytes("X-PC-TV", reply.cover).unwrap());
                }
                if let Some(cookie) = reply.cookie {
                    response.add_header(Header::from_bytes("Set-Cookie", cookie).unwrap());
                }
                // Not here, where a phone that does not read would hold up all others.
                std::thread::spawn(move || req.respond(response));
            }
            release(port);
        });
        Ok(Self {
            addr,
            name: host_name,
            bridge,
            stop,
            worker: Some(worker),
            access,
        })
    }
}

struct Reply {
    code: u16,
    body: String,
    cookie: Option<String>,
    allow_origin: Option<String>,
    // What covers the menu, see `cover`.
    cover: &'static str,
}
impl Default for Reply {
    fn default() -> Self {
        Self {
            code: 403,
            body: String::new(),
            cookie: None,
            allow_origin: None,
            cover: "",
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
    let direction = if crate::i18n::rtl() { "rtl" } else { "ltr" };
    let lang = crate::i18n::chrome_locale().0;
    let mut html = format!(r#"<!doctype html><html dir="{direction}" lang="{lang}">"#);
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
    html.replace("// Live editing is inserted here by remote::page.", include_str!("remote/live.js"))
        .replace("// Tap timing is inserted here by remote::page.", include_str!("remote/taps.js"))
        .replace("TAP_LIMIT", &taps::LIMIT.as_millis().to_string())
}

fn handle(
    req: &mut Request,
    state: &Mutex<Access>,
    menu: &slint::Weak<MenuWindow>,
    addr: SocketAddrV4,
    name: Option<&str>,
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
    if !known(host, addr, name) {
        return reply;
    }
    let origin = header(req, "Origin");
    if req.method() == &Method::Get
        && let Some(id) = req.url().strip_prefix("/find/")
    {
        if let Some(proof) = access.proof(id, origin) {
            reply.code = 200;
            reply.allow_origin = Some(origin.to_owned());
            reply.body = proof.to_owned();
        }
        return reply;
    }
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
    if matches!(req.url(), "/pair" | "/resume") {
        let resume = req.url() == "/resume";
        let result = if resume {
            access.resume(value)
        } else {
            access.pair(value, client.to_string())
        };
        match result {
            Ok(token) => {
                if name == Some(host) {
                    access.follow_name(&token);
                }
                access.save();
                reply.code = 200;
                reply.body = mode(&access).into();
                let scope = if req.secure() {
                    "Path=/; Secure"
                } else if access.windows_http {
                    "Path=/pc-tv/"
                } else {
                    "Path=/"
                };
                reply.cookie = Some(format!(
                    "pctv_{}={token}; {scope}; Max-Age=31536000; HttpOnly; SameSite=Strict",
                    addr.port()
                ));
                if resume {
                    return reply;
                }
                let names: Vec<String> = access.phones.iter().map(|p| p.name.clone()).collect();
                let _ = menu.upgrade_in_event_loop(move |window| {
                    let ui = window.global::<Ui>();
                    ui.set_phones(slint::ModelRc::from(
                        names
                            .iter()
                            .map(|n| n.as_str().into())
                            .collect::<Vec<slint::SharedString>>()
                            .as_slice(),
                    ));
                    if ui.get_page() == Page::Pairing {
                        ui.set_section(Section::Phones);
                        crate::navigation::go(&ui, Page::Settings, 10);
                    }
                    window.set_message(t("paired").into());
                });
            }
            Err(code) => reply.code = code,
        }
        return reply;
    }
    let Some(phone) = (value == "remote")
        .then(|| access.paired(header(req, "Cookie"), addr.port()))
        .flatten()
    else {
        reply.body = "unpaired".into();
        return reply;
    };
    if req.url() == "/live" {
        let token = phone.token.clone();
        drop(access);
        return live::receive(menu, token, req.as_reader());
    }
    if req.url() == "/name" {
        let token = phone.token.clone();
        drop(access);
        let mut name = String::new();
        if req.as_reader().take(97).read_to_string(&mut name).is_err()
            || name.len() > 96 || name.chars().count() > 24
            || (!name.is_empty() && name.trim().is_empty())
            || name.chars().any(char::is_control)
        {
            reply.code = 400;
            return reply;
        }
        let mut access = state.lock().unwrap();
        let Some(phone) = access.phones.iter_mut().find(|p| p.token == token) else {
            return reply;
        };
        if !name.is_empty() {
            phone.name = name.trim().to_owned();
        }
        reply.body = phone.name.clone();
        reply.code = 200;
        if !name.is_empty() {
            access.save();
        }
        return reply;
    }
    if req.url() == "/recovery" {
        reply.code = 200;
        reply.body = phone.credentials().unwrap_or_default();
        return reply;
    }
    if matches!(req.url(), "/status" | "/popups/ask" | "/popups/block") {
        // Not even this setting changes before someone has signed in.
        if req.url() != "/status" && !crate::signin::LOCKED.load(Ordering::Relaxed) {
            access.popups.set_blocked(req.url() == "/popups/block");
        }
        reply.code = 200;
        reply.body = mode(&access).into();
        reply.cover = cover(
            crate::sleep::ASLEEP.load(Ordering::Relaxed),
            crate::signin::LOCKED.load(Ordering::Relaxed),
        );
        return reply;
    }
    drop(access);
    let (url, tap) = taps::split(req.url());
    let url = url.to_owned();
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
    // Answered once the menu has handled the tap, so the phone sees that it is stuck.
    let sent = if let Some(tap) = tap {
        taps::carry_out(menu, tap, move |menu| input(menu, &url, ""))
    } else {
        menu.upgrade_in_event_loop(move |menu| input(&menu, &url, &text))
            .is_ok()
    };
    if sent {
        reply.code = 200;
    }
    reply
}

/// What the phone's page shows in place of its buttons.
fn cover(asleep: bool, locked: bool) -> &'static str {
    match (asleep, locked) {
        (true, _) => "asleep",
        (_, true) => "locked",
        _ => "",
    }
}

/// Until someone has signed in on the TV, a phone can turn its screen on,
/// which then shows the sign-in screen, and nothing else.
fn turned_away(ui: &Ui) -> bool {
    if ui.get_locked() && ui.get_asleep() {
        ui.invoke_activity();
    }
    ui.get_locked()
}

pub(crate) fn input(menu: &MenuWindow, url: &str, text: &str) {
    let ui = menu.global::<Ui>();
    if turned_away(&ui) {
        return;
    }
    let waking = ui.get_asleep() || ui.get_countdown() > 0;
    ui.invoke_activity();
    // The terminal covers the menu, which must not take keys unseen.
    if ui.get_terminal_open() {
        if url == "/key/home" {
            crate::developer::close_terminal();
        }
        return;
    }
    // What wakes the TV does nothing else, in an app neither.
    if waking {
        return;
    }
    // An app covers it too, and gets them instead.
    if ui.get_app_front() {
        let action = url.strip_prefix("/pointer/");
        return match action.and_then(pointer::Event::query) {
            Some(event) => event.dispatch(menu),
            None => crate::apps::phone(menu, url, text),
        };
    }
    if ui.get_page() == Page::Pairing {
        return;
    }
    let window = menu.window();
    let key = |s: slint::SharedString| {
        window.dispatch_event(WindowEvent::KeyPressed { text: s.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text: s });
    };
    if url == "/text" {
        // Text is for a field. A space would answer what covers it.
        let low = menu.global::<crate::Low>().get_left() > 0;
        if low || ui.get_update_notice() || !menu.global::<crate::Media>().get_ask().is_empty() {
            return;
        }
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
            // A held Back is special over an app only.
            "back" | "hold" => Key::Escape,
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
fn phone_port_is_free_while_another_thread_still_accepts() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let accepting = listener.try_clone().unwrap();
    let thread = std::thread::spawn(move || accepting.accept().is_err());
    std::thread::sleep(Duration::from_millis(50));
    assert!(TcpListener::bind(address).is_err());
    release(listener);
    assert!(thread.join().unwrap());
    assert!(TcpListener::bind(address).is_ok());
}

/// Whoever is in the network can send this without having paired. With
/// tiny_http as published it ends the program, leaves nobody to answer the
/// phones, or takes more memory, threads or files each time.
#[test]
fn no_stranger_ends_or_blocks_the_phone_server() {
    use std::io::Write;
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(true).unwrap();
    let network = lan(true).unwrap();
    let remote = Remote::listen(menu.as_weak(), false, Default::default(), network).unwrap();
    let host = authority(&remote.addr.ip().to_string(), remote.addr.port());
    let connect = || {
        let stream = TcpStream::connect(remote.addr).unwrap();
        let limit = Some(Duration::from_secs(5));
        stream.set_read_timeout(limit).unwrap();
        stream.set_write_timeout(limit).unwrap();
        stream
    };
    let get = format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n");
    let answer = |mut stream: &TcpStream| {
        let mut code = [0; 12];
        let _ = stream.read_exact(&mut code);
        String::from_utf8_lossy(&code[9..]).into_owned()
    };
    // The connections stay open, so that nothing frees the server but itself.
    let mut open = Vec::new();
    let line = "x".repeat(20_000);
    for (version, header, code) in [
        ("1.1", "Content-Length: 999999999999999", "400"),
        ("1.1", "Content-Length: 5000", "400"),
        ("1.1", "Content-Length: 5", ""),
        ("1.1", "Expect: 100-continue", "400"),
        ("1.1", "Transfer-Encoding: chunked", "400"),
        ("2.0", "Content-Length: 0", "400"),
        ("1.1", &line, ""),
    ] {
        let sent = format!("POST / HTTP/{version}\r\n{header}\r\n\r\n");
        let mut stream = connect();
        stream.write_all(sent.as_bytes()).unwrap();
        if !code.is_empty() {
            assert_eq!(answer(&stream), code, "{sent}");
        }
        open.push(stream);
        let mut phone = connect();
        phone.write_all(get.as_bytes()).unwrap();
        assert_eq!(answer(&phone), "200", "{sent}");
    }
    // One that asks for the page over and over and never reads it.
    let mut deaf = connect();
    let soon = Some(Duration::from_secs(1));
    deaf.set_write_timeout(soon).unwrap();
    for _ in 0..2000 {
        if deaf.write_all(get.as_bytes()).is_err() {
            break;
        }
    }
    let mut phone = connect();
    phone.write_all(get.as_bytes()).unwrap();
    assert_eq!(answer(&phone), "200", "unread pages");
    // The rest of many connections is closed at once.
    open.extend((0..200).map(|_| connect()));
    assert_eq!(answer(&open[open.len() - 1]), "\0\0\0");
    drop((open, deaf));
    std::thread::sleep(Duration::from_millis(500));
    let mut phone = connect();
    phone.write_all(get.as_bytes()).unwrap();
    assert_eq!(answer(&phone), "200", "after many connections");
}

#[test]
fn the_page_and_the_tv_share_the_limit_for_taps() {
    let page = page();
    assert!(page.contains(&format!("tapLimit = {};", taps::LIMIT.as_millis())));
    assert!(!page.contains("is inserted here"));
}

#[test]
fn phone_page_answers_to_its_own_name_only() {
    assert_eq!(local_name("pctv\n").as_deref(), Some("pctv.local"));
    assert_eq!(
        local_name("Living-Room.lan").as_deref(),
        Some("living-room.local")
    );
    assert_eq!(local_name(""), None);
    assert_eq!(local_name("a b"), None);
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(true).unwrap();
    let addr = SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 7), 80);
    let state = Mutex::new(Access::default());
    state.lock().unwrap().listen_at(addr, false, true);
    let call = |name, method, path: &str, headers: &[(&str, &str)]| {
        let request = tiny_http::TestRequest::new()
            .with_method(method)
            .with_path(path);
        let mut request: Request = headers
            .iter()
            .fold(request, |request, (key, value)| {
                request.with_header(Header::from_bytes(*key, *value).unwrap())
            })
            .into();
        let client = Ipv4Addr::new(192, 168, 1, 9);
        handle(&mut request, &state, &menu.as_weak(), addr, name, client)
    };
    let name = Some("pctv.local");
    let get = |name, host| call(name, Method::Get, "/", &[("Host", host)]).code;
    assert_eq!(
        (get(name, "192.168.1.7"), get(name, "pctv.local")),
        (200, 200)
    );
    assert_eq!(get(None, "pctv.local"), 403);
    for host in [
        "",
        "pctv",
        "local",
        "example.org",
        "x.pctv.local",
        "pctv.local.example.org",
        "pctv.local:8080",
        "192.168.1.8",
    ] {
        assert_eq!(get(name, host), 403, "{host}");
    }
    // Only the page's own origin may pair, and the address is another one.
    let pin = state.lock().unwrap().issue().unwrap();
    let pair = |host, origin| {
        let headers = [("Host", host), ("Origin", origin), ("X-PC-TV", &*pin)];
        call(name, Method::Post, "/pair", &headers)
    };
    for origin in [
        "http://example.org",
        "http://192.168.1.7",
        "https://pctv.local",
        "null",
    ] {
        assert_eq!(pair("pctv.local", origin).code, 403, "{origin}");
    }
    assert_eq!(pair("192.168.1.7", "http://pctv.local").code, 403);
    let cookie = pair("pctv.local", "http://pctv.local").cookie.unwrap();
    // The browser keeps the cookie at the name, which leads to a new address
    // in the same network too, so it stays valid there.
    let mut state = state.lock().unwrap();
    assert!(state.paired(&cookie, 80).unwrap().credentials().is_none());
    state.bind(Some(Ipv4Addr::new(192, 168, 1, 8)));
    assert!(state.authorized(&cookie, 80));
    state.bind(Some(Ipv4Addr::new(192, 168, 2, 8)));
    assert_eq!(state.count(), 0);
}

#[test]
fn a_locked_box_can_only_be_turned_on_by_a_phone() {
    assert_eq!(cover(false, false), "");
    assert_eq!(cover(true, true), "asleep");
    assert_eq!(cover(false, true), "locked");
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
#[ignore = "Requires the reserved Windows IP path, WSLg, node.exe, Chrome and Playwright"]
fn phone_touchpad_lan() {
    use std::io::Write;
    assert!(std::env::var_os("PC_TV_LAN_HELPER").is_some());
    let menu = crate::dashboard(false).unwrap();
    menu.show().unwrap();
    let remote = Remote::listen(
        menu.as_weak(),
        true,
        Default::default(),
        lan(false).unwrap(),
    )
    .unwrap();
    assert!(remote.on_windows_http());
    // Simulate the prior lease in memory. All real requests go to this test listener.
    let setup = {
        let mut state = remote.access.lock().unwrap();
        let previous = state.endpoint.map(|ip| {
            let [a, b, c, d] = ip.octets();
            let old = Ipv4Addr::new(a, b, c, if d > 10 { d - 10 } else { d + 10 });
            state.bind(Some(old));
            let pin = state.issue().unwrap();
            state.pair(&pin, "previous".into()).unwrap();
            let credentials = state.phones[0].credentials().unwrap();
            state.bind(Some(ip));
            serde_json::json!({"old": format!("http://{old}/pc-tv/"), "credentials": credentials})
        });
        serde_json::json!({"pin": state.issue().unwrap(), "previous": previous}).to_string()
    };
    let mut browser = Command::new("node.exe")
        .arg("tests/phone-touch.cjs")
        .arg(remote.url())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    browser
        .stdin
        .take()
        .unwrap()
        .write_all(setup.as_bytes())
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
    assert!(((ui.get_cursor_x() - 0.5) * size.width - 252.).abs() < 2.);
    assert!(((ui.get_cursor_y() - 0.5) * size.height + 128.).abs() < 2.);
}
