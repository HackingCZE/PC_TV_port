//! Chrome owns the whole browser UI, including its menus and account picker.
//! A private X server keeps popups inside the Wayland window.
mod display;
mod focus;
static FIELD_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn field_id() -> u32 {
    FIELD_ID.load(std::sync::atomic::Ordering::Relaxed)
}
mod input;
pub(crate) mod surface;

use crate::i18n::t;
use crate::{MenuWindow, Page, Ui, Web, WebArea, navigation};
use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer, platform::Key};
use std::cell::RefCell;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use tv_core::protocol::Website;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Size {
    width: u16,
    height: u16,
}

impl Size {
    // Xvfb limits RandR modes to its startup dimensions.
    const MAX: Self = Self {
        width: 4096,
        height: 2304,
    };

    fn of(window: &MenuWindow) -> Self {
        let size = window.window().size();
        Self {
            width: size.width.clamp(640, Self::MAX.width.into()) as u16,
            height: size.height.clamp(360, Self::MAX.height.into()) as u16,
        }
    }
}
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
/// Addresses of favorites without the orange focus ring. A running Chrome
/// keeps the list it started with.
pub static RING_OFF: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// YouTube's interface for televisions, made for arrow keys. It turns away
/// everything but televisions, so a favorite in TV mode runs in a Chrome of
/// its own that says it is one. Google does not support this and may close it.
/// How long a player's overlay stays after the last key or pointer move.
/// Chosen by eye, adjust if the clock leaves too early or too late.
const OVERLAY: Duration = Duration::from_secs(5);
/// Chrome that has not closed after this long waits for an answer, such as
/// whether to leave a page with unsaved text, or it hangs. From then on Close
/// in Running apps offers to force it.
const ASKS: Duration = Duration::from_secs(4);
/// Chrome that goes on this long after its question was answered stays open.
const STAYS: Duration = Duration::from_secs(2);

/// Whether Chrome is playing media. Chrome tells the desktop so for the media
/// keys (MPRIS). Unlike the page script this also holds for a player in a
/// frame of another site, where the script cannot go without stopping players
/// that refuse to run under developer tools.
fn playing(chrome: u32) -> bool {
    Command::new("busctl")
        .args(["--user", "--timeout=1", "get-property"])
        .arg(format!("org.mpris.MediaPlayer2.chromium.instance{chrome}"))
        .args(["/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player", "PlaybackStatus"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|reply| reply.stdout.windows(7).any(|part| part == b"Playing"))
}

pub(crate) const CHROME: &str = "/usr/bin/google-chrome-stable";
// image/install.sh puts this script on the installed system and lets the
// session user run it as root. It is absent in development.
pub(crate) const INSTALLER: &str = "/opt/pctv/install-chrome.sh";
pub(crate) static INSTALLING: AtomicBool = AtomicBool::new(false);

/// The download is offered only where the image provides its installer.
fn offers_install(chrome: &Path, installer: &Path) -> bool {
    !chrome.exists() && installer.exists()
}

/// The line shown while Chrome is downloaded and installed. An installer from
/// an older image, or a server that keeps the size to itself, gives no percentage.
fn waiting(percent: Option<u8>) -> String {
    match percent {
        None => t("chrome.install.wait").into(),
        Some(100..) => t("chrome.install.finish").into(),
        Some(n) => t("chrome.install.percent").replace("{percent}", &n.to_string()),
    }
}

// The script prints the percentage downloaded as a number on its own line. Its
// messages go to the log of tv-ui. A run that ends well but leaves no Chrome
// behind counts as failed.
pub(crate) fn install(window: &MenuWindow) {
    if INSTALLING.swap(true, Ordering::Relaxed) {
        return;
    }
    window.global::<Ui>().set_chrome_wait(waiting(None).into());
    let weak = window.as_weak();
    thread::spawn(move || {
        let done = Command::new("sudo")
            .args(["-n", INSTALLER])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .and_then(|mut script| {
                crate::updates::percentages(&mut script, |percent| {
                    let _ = weak.upgrade_in_event_loop(move |window| {
                        let text = waiting(Some(percent));
                        window.global::<Ui>().set_chrome_wait(text.into());
                    });
                });
                script.wait()
            })
            .is_ok_and(|status| status.success())
            && Path::new(CHROME).exists();
        INSTALLING.store(false, Ordering::Relaxed);
        let _ = weak.upgrade_in_event_loop(move |window| {
            window.global::<Ui>().set_chrome_wait("".into());
            window.global::<Web>().invoke_installed(done);
        });
    });
}

/// Chrome's device scale at 100 %, for reading from the sofa.
const SCALE: f64 = 1.125;

/// How much larger than at 100 % Chrome gets at a step of "Size of Chrome".
/// YouTube's television page is drawn for the sofa already and keeps its size.
fn growth(step: i32, television: bool) -> f64 {
    if television {
        1.
    } else {
        1. + 0.25 * f64::from(step.clamp(0, 3))
    }
}

/// What this Chrome is started with beyond the switches every Chrome gets.
/// It reads its scale only here, so a new size waits for the next start.
fn switches(size: Size, growth: f64, television: bool) -> Vec<String> {
    let scale = SCALE * growth;
    let mut list = vec![
        format!("--force-device-scale-factor={scale}"),
        // In Chrome's own units, not in pixels.
        format!(
            "--window-size={:.0},{:.0}",
            f64::from(size.width) / scale,
            f64::from(size.height) / scale
        ),
    ];
    if television {
        list.push(format!("--user-agent={TV_AGENT}"));
    }
    list
}

const TV_PAGE: &str = "https://www.youtube.com/tv";
// A PlayStation 4. YouTube sends a Samsung television back to the desktop
// site. Cobalt 26 in this name was reported to stop every video after 45 seconds.
const TV_AGENT: &str = "Mozilla/5.0 (PS4; Leanback Shell) Cobalt/25.lts.40.1035033; compatible;";
// Opaque pixels let Slint copy Chrome frames without blending.
type Pixels = SharedPixelBuffer<Rgb8Pixel>;

enum Event {
    Pointer(f32, f32, i32, f32),
    Key(String, bool, bool, bool),
    Answer(u32, bool),
    /// Open the address in the clipboard, if it holds one.
    Paste,
    Pause,
    Resume(Option<String>),
    /// Close as a window's own button does, so that pages can object.
    Quit,
    /// End at once and without a question, for a Chrome that hangs.
    Kill,
    Resize(Size),
    Direct(Option<u32>),
    Stop,
}

impl Event {
    /// OK, Space, Back or a click, one of which ends any question.
    fn answers(&self) -> bool {
        match self {
            Self::Key(text, ..) => [Key::Return, Key::Space, Key::Escape]
                .iter()
                .any(|key| text.starts_with(char::from(*key))),
            Self::Pointer(_, _, button, _) => *button < 0,
            _ => false,
        }
    }
}

#[derive(Default)]
struct Output {
    frame: Option<Pixels>,
    error: Option<String>,
    closed: bool,
    prompt: Option<(u32, bool)>,
    fullscreen: Option<bool>,
    controls_hidden: Option<bool>,
    playing: Option<bool>,
    downloading: Option<bool>,
    asks: bool,
    stays: bool,
    link: Option<String>,
}

/// The clipboard as an address for a new tab. Only a complete one counts, as
/// any word could pass for `example.org`. `Website` would drop line breaks and
/// escape spaces, so text with either is turned away before.
fn link(text: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(text).ok()?.trim();
    if text.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    Some(Website::parse(text)?.address().to_owned())
}

/// The worker's end of `Output`. What it puts in wakes the UI thread, once until
/// that has looked. So a frame does not wait for a timer, and none has to run
/// fast while the page stands still.
struct Outbox {
    output: Arc<Mutex<Output>>,
    woken: Arc<AtomicBool>,
    window: slint::Weak<MenuWindow>,
}

impl Outbox {
    fn put(&self, change: impl FnOnce(&mut Output)) {
        change(&mut self.output.lock().unwrap());
        if self.woken.swap(true, Ordering::Relaxed) {
            return;
        }
        let woken = self.woken.clone();
        let _ = self.window.upgrade_in_event_loop(move |window| {
            woken.store(false, Ordering::Relaxed);
            window.global::<Web>().invoke_tick();
        });
    }

    /// Whether the UI thread has yet to take the last frame.
    fn behind(&self) -> bool {
        self.output.lock().unwrap().frame.is_some()
    }
}

fn switch_tab(previous: bool) -> Event {
    let key = if previous { Key::PageUp } else { Key::PageDown };
    Event::Key(char::from(key).into(), true, false, false)
}

struct Process(Child);
impl Process {
    /// Ends Chrome, also a stopped one, with the processes it started. They
    /// are its process group, which nothing else is in.
    fn kill(&mut self) {
        use rustix::process::{Pid, Signal, kill_process_group};
        // Its number is its own only until it has been waited for.
        if matches!(self.0.try_wait(), Ok(None))
            && let Some(group) = Pid::from_raw(self.0.id() as i32)
        {
            let _ = kill_process_group(group, Signal::KILL);
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            if let Some(pid) = rustix::process::Pid::from_raw(self.0.id() as i32) {
                let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
            }
            for _ in 0..50 {
                if matches!(self.0.try_wait(), Ok(Some(_))) {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

fn run(
    profile: &Path,
    url: &str,
    switches: Vec<String>,
    mut size: Size,
    rx: mpsc::Receiver<Event>,
    output: &Outbox,
    popups: PopupPolicy,
) -> Result<()> {
    std::fs::create_dir_all(profile)?;
    let display = display::Display::new()?;
    display.resize(size, &[])?;
    let (child, mut pages) = focus::launch(
        Command::new(CHROME)
            .process_group(0)
            .env("DISPLAY", &display.name)
            .env("LANGUAGE", crate::i18n::chrome_locale().0)
            .env("LANG", format!("{}.UTF-8", crate::i18n::chrome_locale().1))
            .arg(format!("--lang={}", crate::i18n::chrome_locale().0))
            .env("XAUTHORITY", display.auth.path())
            .env_remove("WAYLAND_DISPLAY")
            .args([
                "--ozone-platform=x11",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-mode",
                "--force-dark-mode",
                "--enable-spatial-navigation",
                // The DevTools pipe makes Chrome tell pages that a program
                // drives it. YouTube then stops every video within a minute.
                // A person drives this browser, so it says so.
                "--disable-blink-features=AutomationControlled",
                "--window-position=0,0",
            ])
            .args(switches)
            // Extra switches for tuning on a given machine, such as --disable-gpu.
            .args(
                std::env::var("PC_TV_CHROME_FLAGS")
                    .unwrap_or_default()
                    .split_whitespace(),
            )
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null()),
        &RING_OFF.lock().unwrap().clone(),
    )?;
    let mut chrome = Process(child);
    pages.start()?;
    let mut input = input::Input::new(&display.connection)?;
    let mut started = false;
    let mut shown = false;
    let mut pinned = Instant::now();
    let mut dirty = false;
    let mut surface = surface::Presentation::new(None);
    let mut direct = false;
    let mut fullscreen = false;
    let mut controls_hidden = false;
    // The last key or pointer event sent to the page.
    let mut touched = Instant::now();
    // The last one that can answer a question of Chrome since it was asked to
    // close. The question is drawn into its window, so nothing else tells.
    let mut answered: Option<Instant> = None;
    let mut drawn = Instant::now();
    // Asked once a second on a thread of its own, so the question never
    // holds up a frame. The thread ends when this function returns.
    let media = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watched = Arc::downgrade(&media);
    let pid = chrome.0.id();
    thread::spawn(move || {
        while let Some(media) = watched.upgrade() {
            media.store(playing(pid), std::sync::atomic::Ordering::Relaxed);
            drop(media);
            thread::sleep(Duration::from_secs(1));
        }
    });
    let mut page_playing = false;
    let mut downloading = false;
    let mut quit: Option<Instant> = None;
    let mut windows = display::Windows::default();
    // Since when, how many and how long: frames presented without Slint.
    let mut meter = (Instant::now(), 0u32, Duration::ZERO);
    #[derive(PartialEq, Clone, Copy)]
    enum Request {
        Tab(u64),
        Window(u32),
    }
    let mut ticket = 0u32;
    let mut prompt = None;
    let mut requested = None;
    let start = Instant::now();
    loop {
        let deadline = Instant::now() + Duration::from_millis(16);
        if let Some(status) = chrome.0.try_wait()? {
            if started && status.success() {
                output.put(|out| out.closed = true);
                return Ok(());
            }
            return Err(t("chrome.exit")
                .replace("{status}", &status.to_string())
                .into());
        }
        // A cold start on a slow single core takes far longer than a warm one.
        if !started && start.elapsed() > Duration::from_secs(60) {
            return Err(t("chrome.timeout").into());
        }
        pages.poll()?;
        // A last guard against a browser window that shrank some other way.
        if pinned.elapsed() >= Duration::from_secs(1) {
            pinned = Instant::now();
            display.pin_changed(&windows.open, size)?;
        }
        let waiting = !started;
        if display.changed(&mut started, &mut windows, size)? {
            (dirty, drawn) = (true, Instant::now());
        }
        if let Some(link) = display.link.take() {
            output.put(|out| out.link = Some(link));
        }
        if waiting && started {
            eprintln!("Chrome window after {:.1} s", start.elapsed().as_secs_f32());
        }
        if windows.is_fullscreen() != fullscreen {
            fullscreen = windows.is_fullscreen();
            output.put(|out| out.fullscreen = Some(fullscreen));
        }
        // Sleep waits while either report says so. The page script misses a
        // player in a frame of another site, Chrome's own report a muted one.
        let media_playing = media.load(std::sync::atomic::Ordering::Relaxed);
        let now_playing = pages.playing() || media_playing;
        if now_playing != page_playing {
            page_playing = now_playing;
            output.put(|out| out.playing = Some(page_playing));
        }
        if pages.downloading() != downloading {
            downloading = !downloading;
            output.put(|out| out.downloading = Some(downloading));
        }
        // Without a window it is only busy ending.
        if quit.is_some_and(|since| since.elapsed() >= ASKS) && !windows.open.is_empty() {
            quit = None;
            output.put(|out| out.asks = true);
        }
        // A Chrome that hangs draws nothing after the key.
        if answered.is_some_and(|at| drawn > at && at.elapsed() >= STAYS)
            && !windows.open.is_empty()
        {
            answered = None;
            output.put(|out| out.stays = true);
        }
        // Where the page script reads the player, its report decides. Elsewhere
        // the overlay is taken to leave a few seconds after the last input
        // while Chrome plays. Over a paused video the clock stays.
        let hidden = fullscreen
            && (pages.controls_hidden() || (media_playing && touched.elapsed() > OVERLAY));
        if controls_hidden != hidden {
            controls_hidden = hidden;
            output.put(|out| out.controls_hidden = Some(hidden));
        }
        // The native map request and the DevTools page arrive independently.
        // Moving an existing tab into a window may not create a new page.
        let mut request = if let Some(tab) = pages.tab(windows.pending.is_none()) {
            Some(Request::Tab(tab))
        } else if let Some(id) = windows.pending {
            let since = requested.get_or_insert_with(Instant::now);
            (pages.waiting() || since.elapsed() >= Duration::from_secs(1))
                .then_some(Request::Window(id))
        } else {
            requested = None;
            if matches!(prompt, Some(Request::Window(_))) {
                pages.answer(false)?;
            }
            None
        };
        // Reject paused targets before publishing a prompt or waiting on the UI.
        // A window without one is no popup: a restored one, Ctrl+N or a moved tab.
        if popups.blocked()
            && pages.waiting()
            && let Some(rejected) = request.take()
        {
            requested = None;
            pages.answer(false)?;
            if let Request::Window(window) = rejected {
                windows.answer(&display.connection, window, false)?;
            }
        }
        if request != prompt {
            prompt = request;
            ticket = ticket.wrapping_add(1).max(1);
            let id = if prompt.is_some() { ticket } else { 0 };
            let tab = matches!(prompt, Some(Request::Tab(_)));
            output.put(|out| out.prompt = Some((id, tab)));
        }
        let blocked = pages.checking() || windows.pending.is_some() || prompt.is_some();
        let visible = direct && fullscreen && !blocked && started;
        if !visible {
            dirty |= surface.hide();
        }
        // Copying a frame that replaces one nobody has seen is wasted. The change
        // stays noted and is copied once the UI thread took the last frame.
        let behind = !visible && output.behind();
        if (dirty || surface.exposed()) && started && !blocked && !behind {
            if !std::mem::replace(&mut shown, true) {
                eprintln!(
                    "Chrome picture after {:.1} s",
                    start.elapsed().as_secs_f32()
                );
            }
            let presenting = Instant::now();
            if visible && surface.present(&display, size) {
                meter.1 += 1;
                meter.2 += presenting.elapsed();
            } else {
                let frame = display.capture(size)?;
                output.put(|out| out.frame = Some(frame));
            }
            if meter.0.elapsed() >= Duration::from_secs(1) {
                if meter.1 > 0 && crate::fps_on() {
                    crate::chrome_reading(format!(
                        "{:.0} fps · {:.1} ms · Chrome",
                        meter.1 as f32 / meter.0.elapsed().as_secs_f32(),
                        meter.2.as_secs_f32() * 1000. / meter.1 as f32
                    ));
                }
                meter = (Instant::now(), 0, Duration::ZERO);
            }
            dirty = false;
        }
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Ok(Event::Kill) => {
                    chrome.kill();
                    return Ok(());
                }
                Ok(Event::Direct(parent)) => {
                    direct = parent.is_some();
                    if direct {
                        surface.parent = parent;
                    }
                    dirty = true;
                }
                Ok(Event::Pause) => {
                    surface.hide();
                    if answered.take().is_some_and(|at| drawn > at) {
                        output.put(|out| out.stays = true);
                    }
                    // Only this Chrome instance is in the group. The UI and the
                    // private display stay responsive. Always thaw before shutdown.
                    use rustix::process::{Pid, Signal, kill_process_group};
                    let group = Pid::from_raw(chrome.0.id() as i32).ok_or("Chrome PID")?;
                    kill_process_group(group, Signal::STOP)?;
                    let action = loop {
                        match rx.recv_timeout(Duration::from_secs(1)) {
                            Ok(event @ (Event::Resume(_) | Event::Quit)) => break event,
                            // The kernel can end it here when memory runs out.
                            Err(mpsc::RecvTimeoutError::Timeout)
                                if chrome.0.try_wait()?.is_some() =>
                            {
                                break Event::Resume(None);
                            }
                            Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                                break Event::Stop;
                            }
                            Ok(Event::Kill) => {
                                chrome.kill();
                                return Ok(());
                            }
                            _ => {}
                        }
                    };
                    kill_process_group(group, Signal::CONT)?;
                    match action {
                        Event::Resume(Some(url)) => pages.open(&url)?,
                        Event::Quit => {
                            windows.close(&display.connection)?;
                            quit = Some(Instant::now());
                        }
                        Event::Stop => return Ok(()),
                        _ => {}
                    }
                    dirty = true;
                    break;
                }
                Ok(Event::Paste) => display.paste()?,
                Ok(Event::Quit) => {
                    answered = None;
                    windows.close(&display.connection)?;
                    quit = Some(Instant::now());
                }
                // Opened again while it was closing.
                Ok(Event::Resume(Some(url))) => pages.open(&url)?,
                Ok(Event::Resize(next)) if size != next => {
                    display.resize(next, &windows.open)?;
                    size = next;
                    dirty = true;
                }
                Ok(Event::Answer(id, allow)) if id == ticket && prompt.is_some() => {
                    requested = None;
                    pages.answer(allow)?;
                    if let Some(Request::Window(window)) = prompt.take() {
                        windows.answer(&display.connection, window, allow)?;
                    }
                }
                Ok(event) if started && !blocked => {
                    touched = Instant::now();
                    if event.answers() {
                        answered = Some(touched);
                    }
                    input.send(event, size)?
                }
                Ok(event @ Event::Pointer(_, _, -3..=-1, _)) => input.send(event, size)?,
                _ => {}
            }
            if Instant::now() >= deadline {
                break;
            }
        }
    }
}

struct Chrome {
    tx: mpsc::Sender<Event>,
    output: Arc<Mutex<Output>>,
    worker: Option<thread::JoinHandle<()>>,
    size: Size,
    last_resize: Instant,
    direct: bool,
    restore_maximized: Option<bool>,
    television: bool,
    /// When the user first asked it to close.
    asked: Option<Instant>,
}
impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.tx.send(Event::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Clone, Default)]
pub struct PopupPolicy(Arc<AtomicBool>);

impl PopupPolicy {
    pub fn blocked(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn set_blocked(&self, blocked: bool) {
        self.0.store(blocked, Ordering::Relaxed);
    }
}

#[derive(Clone, Default)]
pub struct Browser(
    Rc<RefCell<Option<Chrome>>>,
    PopupPolicy,
    // What to open once the Chrome being downloaded is installed, or once the
    // other Chrome has closed.
    Rc<RefCell<Option<(Option<String>, bool)>>>,
);

impl Browser {
    pub fn popup_policy(&self) -> PopupPolicy {
        self.1.clone()
    }

    pub fn open(&self, window: &MenuWindow, address: Option<&str>, television: bool) {
        let ui = window.global::<Ui>();
        if ui.get_locked() {
            return;
        }
        // Without Chrome the browser page asks whether to download it, or
        // waits for a download that already runs.
        let installing = INSTALLING.load(Ordering::Relaxed);
        if installing || offers_install(Path::new(CHROME), Path::new(INSTALLER)) {
            // A Chrome that failed to start is still held. Nothing can run here.
            self.0.replace(None);
            self.2.replace(Some((address.map(str::to_owned), television)));
            let web = window.global::<Web>();
            web.set_ready(false);
            web.set_fullscreen(false);
            web.set_status("".into());
            web.set_pending(if installing { 0 } else { -1 });
            web.set_allow(true);
            navigation::go(&ui, Page::Browser, 0);
            return;
        }
        // The television page and the plain browser are two Chromes and only
        // one runs at a time. The other closes as with Close and on the screen,
        // as it may ask about typed text or a download. See `on_close`.
        let other = self
            .0
            .borrow()
            .as_ref()
            .is_some_and(|chrome| chrome.television != television);
        if other {
            if ui.get_chrome_paused() {
                self.resume(window, None);
            }
            self.2.replace(Some((address.map(str::to_owned), television)));
            return self.ask(window);
        }
        if ui.get_chrome_paused() {
            // The user goes on with it, so the next Close asks it again.
            if let Some(chrome) = self.0.borrow_mut().as_mut() {
                chrome.asked = None;
            }
            return self.resume(window, address);
        }
        let address = address.unwrap_or("https://www.google.com/");
        let root = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
        let Some(root) = root else {
            window.set_message(t("chrome.profile").into());
            return;
        };
        // Its own profile keeps the television name away from other sites.
        let profile = if television { "chrome-tv" } else { "chrome" };
        self.start(window, address, root.join("pc-tv-port").join(profile), television);
    }

    fn resume(&self, window: &MenuWindow, address: Option<&str>) {
        let ui = window.global::<Ui>();
        ui.set_chrome_paused(false);
        self.fullscreen(window, window.global::<Web>().get_fullscreen());
        self.send(Event::Resume(address.map(str::to_owned)));
        navigation::go(&ui, Page::Browser, 0);
    }

    #[cfg(test)]
    pub(crate) fn open_profile(&self, window: &MenuWindow, address: &str, profile: PathBuf) {
        self.start(window, address, profile, false);
    }

    fn start(&self, window: &MenuWindow, address: &str, profile: PathBuf, television: bool) {
        let web = window.global::<Web>();
        web.set_pending(0);
        web.set_fullscreen(false);
        web.set_controls_hidden(false);
        web.set_television(television);
        let growth = growth(window.global::<Ui>().get_chrome_size(), television);
        web.set_growth(growth as f32);
        web.set_playing(false);
        web.set_downloading(false);
        web.set_closing(false);
        web.set_status(t("chrome.start").into());
        web.set_ready(false);
        web.set_area(WebArea::Page);
        web.set_selected(2);
        web.set_back_held(false);
        web.set_after_escape(false);
        let (tx, rx) = mpsc::channel();
        let output = Arc::new(Mutex::new(Output::default()));
        let outbox = Outbox {
            output: output.clone(),
            woken: Arc::default(),
            window: window.as_weak(),
        };
        let url = address.to_owned();
        let language = crate::i18n::current();
        let size = Size::of(window);
        let switches = switches(size, growth, television);
        let popups = self.popup_policy();
        let worker = thread::spawn(move || {
            crate::i18n::use_language(language);
            if let Err(e) = run(&profile, &url, switches, size, rx, &outbox, popups) {
                eprintln!("Chrome: {e}");
                outbox.put(|out| out.error = Some(format!("{} · {e}", t("chrome.error"))));
            }
        });
        self.0.replace(Some(Chrome {
            tx,
            output,
            worker: Some(worker),
            size,
            last_resize: Instant::now(),
            direct: false,
            restore_maximized: None,
            television,
            asked: None,
        }));
        navigation::go(&window.global::<Ui>(), Page::Browser, 0);
    }

    // Only undo fullscreen when Chrome requested it. The TV session itself
    // may already be fullscreen before the browser opens.
    fn fullscreen(&self, window: &MenuWindow, active: bool) {
        let mut current = self.0.borrow_mut();
        let Some(chrome) = current.as_mut() else {
            return;
        };
        let host = window.window();
        if active {
            if chrome.restore_maximized.is_none() && !host.is_fullscreen() {
                chrome.restore_maximized = Some(host.is_maximized());
                host.set_fullscreen(true);
            }
        } else if let Some(maximized) = chrome.restore_maximized.take() {
            host.set_fullscreen(false);
            if maximized {
                host.set_maximized(true);
            }
        }
    }

    fn send(&self, event: Event) {
        if let Some(chrome) = self.0.borrow().as_ref() {
            let _ = chrome.tx.send(event);
        }
    }

    /// Asks Chrome to close. One left open in the background wakes up for it.
    /// It is not forced: the pages may ask first, see `aside`.
    pub fn quit(&self, window: &MenuWindow) {
        let web = window.global::<Web>();
        // Before its first picture there is nothing to lose or to ask about.
        if !web.get_ready() {
            return web.invoke_close();
        }
        web.set_closing(true);
        self.send(Event::Quit);
    }

    /// Close chosen by the user. Chrome that is still there a while after that
    /// can be forced to close, but only through a question.
    pub fn close(&self, window: &MenuWindow) {
        let late = |chrome: &Chrome| chrome.asked.is_some_and(|at| at.elapsed() >= ASKS);
        if self.0.borrow().as_ref().is_some_and(late) {
            return navigation::go(&window.global::<Ui>(), Page::Force, 0);
        }
        self.ask(window);
    }

    /// Asks Chrome to close because the user wants it to.
    pub fn ask(&self, window: &MenuWindow) {
        if let Some(chrome) = self.0.borrow_mut().as_mut() {
            chrome.asked.get_or_insert_with(Instant::now);
        }
        self.quit(window);
    }

    /// The user chose in Chrome's own question to stay. The next Close asks again.
    fn stays(&self) {
        self.2.take();
        if let Some(chrome) = self.0.borrow_mut().as_mut() {
            chrome.asked = None;
        }
    }

    /// Chrome has ended, or is ended here.
    fn gone(&self, window: &MenuWindow) {
        self.fullscreen(window, false);
        self.0.take();
        let web = window.global::<Web>();
        web.set_closing(false);
        web.set_downloading(false);
        web.set_playing(false);
        web.set_ready(false);
        web.set_frame(Image::default());
        let ui = window.global::<Ui>();
        ui.set_chrome_paused(false);
        crate::status(&ui, [1; 4]);
        // Nothing is left to force.
        if ui.get_page() == Page::Force {
            navigation::go(&ui, Page::Switcher, 0);
        }
    }

    fn crashed(&self, window: &MenuWindow) {
        self.gone(window);
        window.set_message(t("app.crashed").replace("{app}", "Google Chrome").into());
    }

    /// Looks after Chrome while another page is shown.
    fn aside(&self, window: &MenuWindow) {
        let web = window.global::<Web>();
        let Some((ended, failed, asks, stays, downloading)) = self.0.borrow().as_ref().map(|chrome| {
            let mut out = chrome.output.lock().unwrap();
            (
                out.closed,
                out.error.is_some(),
                std::mem::take(&mut out.asks),
                std::mem::take(&mut out.stays),
                out.downloading.take(),
            )
        }) else {
            return;
        };
        if let Some(downloading) = downloading {
            web.set_downloading(downloading);
        }
        if stays {
            self.stays();
        }
        if ended {
            self.gone(window);
        } else if failed {
            self.crashed(window);
        } else if asks {
            web.set_closing(false);
            let ui = window.global::<Ui>();
            let menu = matches!(ui.get_page(), Page::Home | Page::Switcher);
            if menu && !ui.get_locked() && !ui.get_app_front() {
                self.resume(window, None);
            } else {
                // Never over another app. The question waits in Chrome.
                self.send(Event::Pause);
                window.set_message(t("app.asks").replace("{app}", "Google Chrome").into());
            }
        }
    }

    pub fn attach(window: &MenuWindow) -> Self {
        let browser = Self::default();
        let web = window.global::<Web>();
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_home(move || {
            let window = weak.unwrap();
            let web = window.global::<Web>();
            if !web.get_ready() {
                return web.invoke_close();
            }
            // Whoever leaves the question open no longer waits for the page.
            state.2.take();
            // Woken up to close, it must not draw its fullscreen page over the
            // menu. The browser page asks for that again.
            if let Some(chrome) = state.0.borrow_mut().as_mut()
                && std::mem::take(&mut chrome.direct)
            {
                let _ = chrome.tx.send(Event::Direct(None));
            }
            state.send(Event::Pause);
            state.fullscreen(&window, false);
            web.set_area(WebArea::Page);
            web.set_back_held(false);
            web.set_after_escape(false);
            let ui = window.global::<Ui>();
            ui.set_chrome_paused(true);
            crate::status(&ui, [2, 1, 1, 1]);
            navigation::go(&ui, Page::Home, 3);
        });
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_close(move || {
            let window = weak.unwrap();
            // Without a Chrome this is a page that waits for the download.
            let next = state.0.borrow().as_ref().and_then(|_| state.2.take());
            state.gone(&window);
            if let Some((address, television)) = next {
                return state.open(&window, address.as_deref(), television);
            }
            navigation::go(&window.global::<Ui>(), Page::Home, 3);
        });
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_aside(move || state.aside(&weak.unwrap()));
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_force(move |force| {
            let window = weak.unwrap();
            if force {
                state.send(Event::Kill);
                state.gone(&window);
            } else {
                state.ask(&window);
            }
        });
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_answer(move |allow| {
            let window = weak.unwrap();
            let web = window.global::<Web>();
            // A negative number is the question whether to download Chrome.
            if web.get_pending() < 0 {
                web.set_pending(0);
                if allow {
                    install(&window);
                } else {
                    web.invoke_close();
                }
                return;
            }
            state.send(Event::Answer(web.get_pending() as u32, allow));
            web.set_pending(0);
        });
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_installed(move |done| {
            let window = weak.unwrap();
            let ui = window.global::<Ui>();
            // The wizard's Chrome step shows the outcome itself.
            if crate::setup::installed(&ui, done) {
                return;
            }
            // The user may have left the waiting page. Then only a note is shown.
            let waiting = ui.get_page() == Page::Browser && state.0.borrow().is_none();
            let wanted = state.2.take();
            match (done, waiting) {
                (true, true) => {
                    if let Some((address, television)) = wanted {
                        state.open(&window, address.as_deref(), television);
                    }
                }
                (true, false) => window.set_message(t("chrome.install.done").into()),
                (false, true) => {
                    window.global::<Web>().set_status(t("chrome.install.failed").into())
                }
                (false, false) => window.set_message(t("chrome.install.failed").into()),
            }
        });
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_tick(move || {
            let window = weak.unwrap();
            let web = window.global::<Web>();
            // The worker's last news may arrive after the page was left. It
            // waits there until the page is back.
            if window.global::<Ui>().get_page() != Page::Browser {
                return;
            }
            let Some(mut out) = state.0.borrow_mut().as_mut().map(|chrome| {
                let size = Size::of(&window);
                if chrome.size != size && chrome.last_resize.elapsed() >= Duration::from_millis(100)
                {
                    chrome.last_resize = Instant::now();
                    chrome.size = size;
                    let _ = chrome.tx.send(Event::Resize(size));
                }
                std::mem::take(&mut *chrome.output.lock().unwrap())
            }) else {
                return;
            };
            if out.closed {
                web.invoke_close();
                return;
            }
            if out.asks {
                web.set_closing(false);
            }
            if out.stays {
                state.stays();
            }
            if let Some(downloading) = out.downloading {
                web.set_downloading(downloading);
            }
            // Chrome that was in use crashed: back to the menu.
            if out.error.is_some() && web.get_ready() {
                eprintln!("Chrome ended while it was in use");
                state.crashed(&window);
                return navigation::go(&window.global::<Ui>(), Page::Home, 3);
            }
            if let Some(frame) = out.frame.take() {
                web.set_frame(Image::from_rgb8(frame));
                web.set_ready(true);
            }
            if let Some(active) = out.fullscreen {
                state.fullscreen(&window, active);
                web.set_fullscreen(active);
                if active {
                    web.set_area(WebArea::Page);
                }
            }
            if let Some(playing) = out.playing {
                web.set_playing(playing);
            }
            if let Some(hidden) = out.controls_hidden {
                web.set_controls_hidden(hidden);
            }
            if let Some((id, tab)) = out.prompt {
                web.set_tab_prompt(tab);
                web.set_pending(id as i32);
                web.set_allow(false);
                web.set_after_escape(false);
                web.set_back_held(false);
            }
            if let Some(e) = out.error.take() {
                web.set_pending(0);
                web.set_ready(false);
                // Nothing reports the end of playback any more, and the page
                // with the error would keep the TV awake.
                web.set_playing(false);
                state.fullscreen(&window, false);
                web.set_fullscreen(false);
                web.set_status(e.into());
            }
            if let Some(link) = out.link {
                // As for "New tab", see on_shortcut.
                if web.get_television() {
                    return state.open(&window, Some(&link), false);
                }
                state.send(Event::Resume(Some(link)));
            }
            let direct = web.get_uncovered();
            if let Some(chrome) = state.0.borrow_mut().as_mut()
                && chrome.direct != direct
            {
                chrome.direct = direct;
                let parent = if direct {
                    surface::parent(&window)
                } else {
                    None
                };
                let _ = chrome.tx.send(Event::Direct(parent));
            }
        });
        let state = browser.clone();
        web.on_pointer(move |x, y, button, scroll| {
            state.send(Event::Pointer(x, y, button, scroll))
        });
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_shortcut(move |id| {
            let window = weak.unwrap();
            let web = window.global::<Web>();
            web.set_area(WebArea::Page);
            web.set_selected(id);
            // The television Chrome is for YouTube alone. Other sites, Google's
            // search among them, turn its name away, so an address or a new
            // tab opens in the plain Chrome.
            if web.get_television() && matches!(id, 2 | 5) {
                return state.open(&window, Some("https://www.google.com/"), false);
            }
            // Use Chrome's native commands so focus and popups stay in the browser.
            let event = match id {
                0 => return web.invoke_home(),
                1 => Event::Key(char::from(Key::LeftArrow).into(), false, false, true),
                2 => Event::Key("l".into(), true, false, false),
                3 | 4 => switch_tab(id == 3),
                5 => Event::Key("t".into(), true, false, false),
                6 => Event::Paste,
                7 => Event::Key("w".into(), true, false, false),
                8 => Event::Key("m".into(), true, true, false),
                9 => Event::Key("f".into(), false, false, true),
                // Switch between the television page and the plain site. Each
                // is a Chrome of its own, so this closes one and starts the other.
                10 => {
                    let television = !web.get_television();
                    let next = if television {
                        TV_PAGE
                    } else {
                        "https://www.youtube.com/"
                    };
                    return state.open(&window, Some(next), television);
                }
                // Chrome's own fullscreen, for players without a button for it.
                11 => Event::Key(char::from(Key::F11).into(), false, false, false),
                // The bar stays, as one step is rarely enough.
                12 | 13 => {
                    web.set_area(WebArea::Toolbar);
                    let key = if id == 12 { "=" } else { "-" };
                    Event::Key(key.into(), true, false, false)
                }
                _ => return,
            };
            state.send(event);
        });
        let state = browser.clone();
        let weak = window.as_weak();
        web.on_key(move |text, ctrl, shift, alt| {
            let window = weak.unwrap();
            let web = window.global::<Web>();
            let is = |k: Key| text.starts_with(char::from(k));
            if is(Key::Home) {
                web.invoke_home();
            } else if !web.get_ready() && is(Key::Escape) {
                web.invoke_close();
            } else if web.get_area() == WebArea::Tabs && !ctrl && !alt {
                if is(Key::LeftArrow) || is(Key::RightArrow) {
                    state.send(switch_tab(is(Key::LeftArrow)));
                } else if is(Key::DownArrow) || is(Key::Escape) {
                    web.set_area(WebArea::Toolbar);
                } else if is(Key::Return) || text == " " {
                    web.set_area(WebArea::Page);
                }
            } else if web.get_area() == WebArea::Toolbar && !ctrl && !alt {
                let i = web.get_selected();
                if is(Key::UpArrow) {
                    web.set_area(WebArea::Tabs);
                } else if is(Key::LeftArrow) || is(Key::RightArrow) {
                    web.set_selected((i + if is(Key::LeftArrow) { 13 } else { 1 }) % 14);
                } else if is(Key::Return) || text == " " {
                    web.invoke_shortcut(i);
                } else if is(Key::DownArrow) || is(Key::Escape) {
                    web.set_area(WebArea::Page);
                }
            } else {
                web.set_area(WebArea::Page);
                state.send(Event::Key(text.into(), ctrl, shift, alt));
            }
        });
        browser
    }
}

#[test]
fn chrome_that_dies_while_playing_lets_the_tv_sleep() {
    i_slint_backend_testing::init_no_event_loop();
    let (menu, browser) = crate::build_dashboard(false).unwrap();
    menu.global::<Ui>().set_page(Page::Browser);
    let output = Arc::new(Mutex::new(Output {
        playing: Some(true),
        ..Output::default()
    }));
    browser.0.replace(Some(Chrome {
        tx: mpsc::channel().0,
        output: output.clone(),
        worker: None,
        size: Size::of(&menu),
        last_resize: Instant::now(),
        direct: false,
        restore_maximized: None,
        television: false,
        asked: None,
    }));
    menu.global::<Web>().invoke_tick();
    assert!(crate::sleep::blocked(&menu));
    output.lock().unwrap().error = Some("exit".into());
    menu.global::<Web>().invoke_tick();
    assert!(!crate::sleep::blocked(&menu));
}

#[test]
fn chrome_news_wakes_the_page_once_and_waits_for_it() {
    i_slint_backend_testing::init_no_event_loop();
    let (menu, browser) = crate::build_dashboard(false).unwrap();
    let (ui, web) = (menu.global::<Ui>(), menu.global::<Web>());
    let output = Arc::new(Mutex::new(Output::default()));
    let (tx, rx) = mpsc::channel();
    browser.0.replace(Some(Chrome {
        tx,
        output: output.clone(),
        worker: None,
        size: Size::of(&menu),
        last_resize: Instant::now(),
        direct: false,
        restore_maximized: None,
        television: false,
        asked: None,
    }));
    let outbox = Outbox {
        output,
        woken: Arc::default(),
        window: menu.as_weak(),
    };
    assert!(!outbox.behind());
    outbox.put(|out| out.frame = Some(Pixels::new(4, 2)));
    outbox.put(|out| out.playing = Some(true));
    assert!(outbox.woken.load(Ordering::Relaxed) && outbox.behind());
    // Another page leaves everything for the browser page.
    ui.set_page(Page::Home);
    web.invoke_tick();
    assert!(outbox.behind() && !web.get_ready());
    ui.set_page(Page::Browser);
    web.invoke_tick();
    assert!(!outbox.behind() && web.get_ready() && web.get_playing());
    assert_eq!(web.get_frame().size().width, 4);
    assert!(rx.try_recv().is_err());
    // The worker hears when its frames may go around Slint, and when not.
    let direct = || browser.0.borrow().as_ref().unwrap().direct;
    web.set_fullscreen(true);
    web.invoke_tick();
    assert!(direct() && matches!(rx.try_recv(), Ok(Event::Direct(_))));
    // The logo video after waking is drawn by Slint.
    ui.set_intro(true);
    web.invoke_tick();
    assert!(!direct() && matches!(rx.try_recv(), Ok(Event::Direct(None))));
    ui.set_intro(false);
    web.invoke_tick();
    assert!(direct() && matches!(rx.try_recv(), Ok(Event::Direct(_))));
    ui.set_cursor_visible(true);
    web.invoke_tick();
    assert!(!direct() && matches!(rx.try_recv(), Ok(Event::Direct(None))));
}

#[test]
fn only_one_complete_web_address_is_a_link() {
    let open = |text: &str| link(text.as_bytes());
    for text in ["https://example.org/a?b=c#d", "http://127.0.0.1:8096/"] {
        assert_eq!(open(&format!(" {text}\r\n")).as_deref(), Some(text));
    }
    for text in [
        "",
        "word",
        "example.org/page",
        "https://example.org/a b",
        "https://example.org/\nhttps://example.com/",
        "https://exam\tple.org/",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "chrome://settings/",
        "https://user:word@example.org/",
        &format!("https://example.org/{}", "a".repeat(2048)),
    ] {
        assert_eq!(open(text), None, "{text}");
    }
    assert_eq!(link(b"https://example.org/\xff"), None);
}

#[test]
fn chrome_download_is_offered_only_with_the_installer_and_without_chrome() {
    let dir = tempfile::tempdir().unwrap();
    let (present, absent) = (dir.path(), dir.path().join("absent"));
    assert!(offers_install(&absent, present));
    assert!(!offers_install(present, present));
    assert!(!offers_install(&absent, &absent));
}

/// A Chrome without a process, open behind `page`.
#[cfg(test)]
fn pretend(
    menu: &MenuWindow,
    browser: &Browser,
    page: Page,
) -> (mpsc::Receiver<Event>, Arc<Mutex<Output>>) {
    let ui = menu.global::<Ui>();
    let (tx, rx) = mpsc::channel();
    let output = Arc::new(Mutex::new(Output::default()));
    browser.0.replace(Some(Chrome {
        tx,
        output: output.clone(),
        worker: None,
        size: Size::of(menu),
        last_resize: Instant::now(),
        direct: false,
        restore_maximized: None,
        television: false,
        asked: None,
    }));
    menu.global::<Web>().set_ready(true);
    menu.set_message("".into());
    ui.set_chrome_paused(page != Page::Browser);
    crate::status(&ui, [1; 4]);
    navigation::go(&ui, page, 0);
    (rx, output)
}

#[test]
fn size_of_chrome_scales_the_window_but_not_the_television_page() {
    let size = Size {
        width: 1366,
        height: 768,
    };
    // 100 % is what Chrome had before the setting.
    assert_eq!(
        switches(size, growth(0, false), false),
        ["--force-device-scale-factor=1.125", "--window-size=1214,683"]
    );
    assert_eq!(
        switches(size, growth(3, false), false),
        ["--force-device-scale-factor=1.96875", "--window-size=694,390"]
    );
    assert_eq!(
        [1, 2, 9, -1].map(|step| growth(step, false)),
        [1.25, 1.5, 1.75, 1.]
    );
    let television = switches(size, growth(3, true), true);
    assert_eq!(television[0], "--force-device-scale-factor=1.125");
    assert!(television[2].starts_with("--user-agent="));
}

#[test]
fn a_chrome_that_ends_or_asks_leaves_other_apps_alone() {
    i_slint_backend_testing::init_no_event_loop();
    let (menu, browser) = crate::build_dashboard(false).unwrap();
    let (ui, web) = (menu.global::<Ui>(), menu.global::<Web>());
    let start = |page| pretend(&menu, &browser, page);
    // A crash on the screen returns to the menu, one in the background only
    // takes Chrome off the list.
    for (page, after) in [(Page::Browser, Page::Home), (Page::Video, Page::Video)] {
        let (_rx, output) = start(page);
        output.lock().unwrap().error = Some("signal: 11".into());
        if page == Page::Browser {
            web.invoke_tick();
        } else {
            web.invoke_aside();
        }
        assert_eq!(ui.get_page(), after);
        assert!(browser.0.borrow().is_none() && !ui.get_chrome_paused());
        assert!(menu.get_message().contains("Google Chrome"));
    }
    // One closed by its user says nothing.
    let (_rx, output) = start(Page::Switcher);
    output.lock().unwrap().closed = true;
    web.invoke_aside();
    assert_eq!((ui.get_page(), ui.get_chrome_paused()), (Page::Switcher, false));
    assert!(menu.get_message().is_empty());
    // A question comes to the front in the menu, and waits behind a video.
    let (rx, output) = start(Page::Switcher);
    browser.quit(&menu);
    assert!(matches!(rx.try_recv(), Ok(Event::Quit)) && web.get_closing());
    output.lock().unwrap().asks = true;
    web.invoke_aside();
    assert!(matches!(rx.try_recv(), Ok(Event::Resume(None))));
    assert_eq!((ui.get_page(), web.get_closing()), (Page::Browser, false));
    let (rx, output) = start(Page::Video);
    output.lock().unwrap().asks = true;
    web.invoke_aside();
    assert!(matches!(rx.try_recv(), Ok(Event::Pause)));
    assert_eq!((ui.get_page(), ui.get_chrome_paused()), (Page::Video, true));
    assert!(!menu.get_message().is_empty());
    // Behind the sign-in screen it waits as well, and behind another app,
    // which covers the menu without a page of its own.
    for cover in [Ui::set_locked, Ui::set_app_front] {
        let (rx, output) = start(Page::Switcher);
        cover(&ui, true);
        output.lock().unwrap().asks = true;
        web.invoke_aside();
        assert!(matches!(rx.try_recv(), Ok(Event::Pause)));
        assert_eq!(ui.get_page(), Page::Switcher);
        cover(&ui, false);
    }
    // Home during a fullscreen video. Closing wakes Chrome up later, and its
    // picture must not come back over the menu.
    let (rx, _output) = start(Page::Browser);
    browser.0.borrow_mut().as_mut().unwrap().direct = true;
    web.invoke_home();
    assert!(matches!(rx.try_recv(), Ok(Event::Direct(None))));
    assert!(matches!(rx.try_recv(), Ok(Event::Pause)));
}

#[test]
fn only_a_question_forces_a_chrome_that_did_not_close() {
    use slint::Model;
    i_slint_backend_testing::init_no_event_loop();
    let (menu, browser) = crate::build_dashboard(false).unwrap();
    let (ui, web) = (menu.global::<Ui>(), menu.global::<Web>());
    let key = |key: Key| ui.invoke_key(char::from(key).into());
    let close = || menu.invoke_close_app(0);
    let place = || (ui.get_page(), ui.get_focus_id());
    let late = || {
        let mut chrome = browser.0.borrow_mut();
        chrome.as_mut().unwrap().asked = Instant::now().checked_sub(ASKS);
    };
    let (rx, _output) = pretend(&menu, &browser, Page::Switcher);
    // The first Close asks, and so does another one soon after.
    for _ in 0..2 {
        close();
        assert!(matches!(rx.try_recv(), Ok(Event::Quit)));
        assert_eq!(ui.get_page(), Page::Switcher);
    }
    // Then it is a question on Cancel, which Back and Home leave as well.
    late();
    for (answer, after) in [
        (Key::Return, (Page::Switcher, 1)),
        (Key::Escape, (Page::Switcher, 1)),
        (Key::Backspace, (Page::Switcher, 1)),
        (Key::Home, (Page::Home, 3)),
    ] {
        close();
        assert_eq!(place(), (Page::Force, 0));
        key(answer);
        assert_eq!(place(), after);
    }
    // The memory guard only ever asks.
    assert!(rx.try_recv().is_err());
    browser.quit(&menu);
    assert!(matches!(rx.try_recv(), Ok(Event::Quit)));
    assert_eq!(ui.get_page(), Page::Home);
    // Try again asks, Force close does not.
    close();
    key(Key::RightArrow);
    key(Key::Return);
    assert!(matches!(rx.try_recv(), Ok(Event::Quit)));
    close();
    key(Key::RightArrow);
    key(Key::RightArrow);
    key(Key::Return);
    assert!(matches!(rx.try_recv(), Ok(Event::Kill)));
    assert!(browser.0.borrow().is_none() && !ui.get_chrome_paused());
    assert_eq!(place(), (Page::Switcher, 0));
    assert_eq!(ui.get_active().row_count(), 0);

    // Chrome that closes by itself takes the question with it.
    let (_rx, output) = pretend(&menu, &browser, Page::Switcher);
    late();
    close();
    output.lock().unwrap().closed = true;
    web.invoke_aside();
    assert_eq!(place(), (Page::Switcher, 0));
    // One whose question was answered with staying is asked again as well.
    for page in [Page::Browser, Page::Switcher] {
        let (rx, output) = pretend(&menu, &browser, page);
        late();
        output.lock().unwrap().stays = true;
        web.invoke_tick();
        web.invoke_aside();
        navigation::go(&ui, Page::Switcher, 0);
        close();
        assert!(matches!(rx.try_recv(), Ok(Event::Quit)));
        assert_eq!(ui.get_page(), Page::Switcher);
    }
    // One that is opened again is asked first the next time.
    let (rx, _output) = pretend(&menu, &browser, Page::Switcher);
    late();
    browser.open(&menu, None, false);
    assert!(matches!(rx.try_recv(), Ok(Event::Resume(None))));
    web.invoke_home();
    navigation::go(&ui, Page::Switcher, 0);
    close();
    assert_eq!(ui.get_page(), Page::Switcher);
}

#[test]
fn the_other_chrome_is_asked_before_it_makes_way() {
    i_slint_backend_testing::init_no_event_loop();
    let (menu, browser) = crate::build_dashboard(false).unwrap();
    let (ui, web) = (menu.global::<Ui>(), menu.global::<Web>());
    let wanted = || browser.2.borrow().clone();
    let tv = Some((Some(TV_PAGE.to_owned()), true));
    // From Home it comes to the front, where its question can be seen.
    let (rx, output) = pretend(&menu, &browser, Page::Home);
    browser.open(&menu, Some(TV_PAGE), true);
    assert!(matches!(rx.try_recv(), Ok(Event::Resume(None))));
    assert!(matches!(rx.try_recv(), Ok(Event::Quit)));
    assert!(browser.0.borrow().is_some() && wanted() == tv);
    assert_eq!((ui.get_page(), ui.get_chrome_paused()), (Page::Browser, false));
    // The user stays, so closing it later opens nothing.
    output.lock().unwrap().stays = true;
    web.invoke_tick();
    assert!(browser.0.borrow().is_some() && wanted().is_none());
    // The bar on the screen asks again, and Home gives it up as well.
    web.invoke_shortcut(10);
    assert!(matches!(rx.try_recv(), Ok(Event::Quit)) && wanted() == tv);
    web.invoke_home();
    assert!(browser.0.borrow().is_some() && wanted().is_none());
    // Once it has closed the page opens. The lock keeps a real Chrome out.
    let (_rx, output) = pretend(&menu, &browser, Page::Browser);
    web.invoke_shortcut(10);
    ui.set_locked(true);
    output.lock().unwrap().closed = true;
    web.invoke_tick();
    assert!(browser.0.borrow().is_none() && wanted().is_none());
    assert_ne!(ui.get_page(), Page::Home);
}

#[test]
fn a_forced_close_ends_a_stopped_chrome_with_its_processes_only() {
    use rustix::process::{Pid, Signal, kill_process_group};
    use std::io::{BufRead, BufReader};
    let mut other = Command::new("sleep").arg("60").spawn().unwrap();
    // Both ignore SIGTERM and are stopped, as a Chrome that hangs.
    let mut child = Command::new("sh")
        .args(["-c", "trap '' TERM; sleep 60 & echo $!; wait"])
        .process_group(0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut helper = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut helper)
        .unwrap();
    let group = Pid::from_raw(child.id() as i32).unwrap();
    kill_process_group(group, Signal::STOP).unwrap();
    let mut chrome = Process(child);
    chrome.kill();
    assert!(!chrome.0.wait().unwrap().success());
    // Its new parent may take a moment to collect it.
    let stat = format!("/proc/{}/stat", helper.trim());
    let runs = || std::fs::read_to_string(&stat).is_ok_and(|s| !s.contains(") Z "));
    for _ in 0..100 {
        if !runs() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!runs());
    assert!(matches!(other.try_wait(), Ok(None)));
    other.kill().unwrap();
    other.wait().unwrap();
}
