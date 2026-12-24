//! Screens and their modes as xrandr lists them, the mode set at the start and
//! when a cable is plugged in or out, and Settings → Display.
use crate::i18n::t;
use crate::{MenuWindow, Net, Page, Screen, ScreenOutput, ScreenSize, Section, Ui};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{cell::RefCell, collections::BTreeMap, ffi::OsStr, fs, io, path::Path, thread};
use x11rb::connection::Connection;
use x11rb::protocol::randr::{ConnectionExt as _, NotifyMask};

/// One rate of a resolution. The rate is kept as xrandr printed it, because
/// `xrandr --rate` takes it back.
#[derive(Clone)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub rate: String,
    pub current: bool,
    pub preferred: bool,
}

impl Mode {
    pub fn size(&self) -> String {
        format!("{}x{}", self.width, self.height)
    }
}

pub struct Output {
    pub name: String,
    pub modes: Vec<Mode>,
}

/// Laptop panels. Any other output is a screen plugged in, such as the TV.
const PANELS: [&str; 3] = ["eDP", "LVDS", "DSI"];

fn panel(name: &str) -> bool {
    PANELS.iter().any(|p| name.starts_with(p))
}

/// The largest mode chosen by default, as larger ones are slow to draw on the CPU.
const LIMIT: (u32, u32) = (1920, 1080);

/// Connected outputs from `xrandr --query` run with `LC_ALL=C`. Interlaced
/// modes and modes with other names, such as one added with `--newmode`, are
/// left out.
pub fn parse(text: &str) -> Vec<Output> {
    let mut outputs = Vec::new();
    let mut connected = false;
    for line in text.lines() {
        // `*` marks the current rate and `+` the preferred one, which follows
        // a space when the rate is not current: "30.00 +".
        let line = line.replace(" +", "+");
        let mut words = line.split_whitespace();
        if !line.starts_with(char::is_whitespace) {
            let name = words.next().unwrap_or_default().to_owned();
            connected = words.next() == Some("connected");
            if connected {
                outputs.push(Output {
                    name,
                    modes: Vec::new(),
                });
            }
            continue;
        }
        let Some(output) = outputs.last_mut().filter(|_| connected) else {
            continue;
        };
        let Some((width, height)) = words
            .next()
            .and_then(|name| name.split_once('x'))
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        else {
            continue;
        };
        output.modes.extend(words.map(|word| Mode {
            width,
            height,
            rate: word.trim_end_matches(['*', '+']).into(),
            current: word.contains('*'),
            preferred: word.contains('+'),
        }));
    }
    outputs
}

/// The output and mode to set. `saved` is the output, size and rate chosen
/// before, kept while they are listed. Otherwise a screen plugged in wins over
/// the laptop panel, in its best mode.
pub fn pick(outputs: &[Output], saved: Option<(&str, &str, &str)>) -> Option<(String, Mode)> {
    let (name, size, rate) = saved.unwrap_or_default();
    let output = outputs
        .iter()
        .find(|o| o.name == name)
        .or_else(|| outputs.iter().find(|o| !panel(&o.name)))
        .or(outputs.first())?;
    let mode = output
        .modes
        .iter()
        .find(|m| output.name == name && m.size() == size && m.rate == rate)
        .or_else(|| best(&output.modes))?;
    Some((output.name.clone(), mode.clone()))
}

/// The preferred mode, or the first one when none is. One larger than `LIMIT`
/// gives way to the largest that fits, of the same shape if there is one. Of
/// that size, the rate nearest 60 Hz.
fn best(modes: &[Mode]) -> Option<&Mode> {
    let preferred = modes.iter().find(|m| m.preferred).or(modes.first())?;
    let fits = |m: &&Mode| m.width <= LIMIT.0 && m.height <= LIMIT.1;
    let size = if fits(&preferred) {
        preferred
    } else {
        let shape = |m: &&Mode| m.width * preferred.height == m.height * preferred.width;
        modes
            .iter()
            .filter(fits)
            .max_by_key(|m| (shape(m), m.width * m.height))
            .unwrap_or(preferred)
    };
    let off = |m: &&Mode| (m.rate.parse::<f64>().unwrap_or(0.) - 60.).abs();
    modes
        .iter()
        .filter(|m| (m.width, m.height) == (size.width, size.height))
        .min_by(|a, b| off(a).total_cmp(&off(b)))
}

/// xrandr arguments that set `mode` on `output` and turn the other outputs in
/// `text` off, so that choosing the TV turns the laptop panel off. One without
/// a cable counts while it has a place on the desktop, such as `1920x1080+0+0`:
/// a TV just unplugged keeps its mode until it is turned off.
pub fn args(output: &str, mode: &Mode, text: &str) -> Vec<String> {
    let size = mode.size();
    let mut args = vec!["--output", output, "--mode", &size, "--rate", &mode.rate];
    args.extend(["--pos", "0x0", "--primary"]);
    for line in text.lines().filter(|l| !l.starts_with(char::is_whitespace)) {
        let words: Vec<_> = line.split_whitespace().collect();
        let on = match words.get(1) {
            Some(&"connected") => true,
            Some(&"disconnected") => words.iter().any(|word| word.contains('+')),
            _ => false,
        };
        if on && words[0] != output {
            args.extend(["--output", words[0], "--off"]);
        }
    }
    args.into_iter().map(String::from).collect()
}

/// The choice made in Settings, in `display.json` of the configuration folder:
/// `{"output": "HDMI-1", "modes": {"HDMI-1": ["2560x1440", "59.95"]}}`.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    output: String,
    modes: BTreeMap<String, (String, String)>,
}

/// The output and mode to start with: the chosen screen, or the one `pick`
/// gives while that is away, in the mode remembered for it.
fn chosen(outputs: &[Output], saved: &Saved) -> Option<(String, Mode)> {
    let (name, _) = pick(outputs, Some((&saved.output, "", "")))?;
    let mode = wanted(outputs, saved, &name, "", "")?;
    Some((name, mode))
}

/// The message for how `timeout 10 xrandr` ended, None when it worked.
fn failure(code: Option<i32>, stderr: &[u8]) -> Option<String> {
    let stderr = String::from_utf8_lossy(stderr);
    match code {
        Some(0) => None,
        Some(124) => Some(t("display.timeout").into()),
        Some(127) => Some(t("display.missing").into()),
        _ => Some(t("display.failed").replace("{error}", stderr.lines().next().unwrap_or(""))),
    }
}

fn xrandr<S: AsRef<OsStr>>(args: &[S]) -> Result<String, String> {
    let output = Command::new("timeout")
        .args(["10", "xrandr"])
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|_| t("display.missing").to_owned())?;
    match failure(output.status.code(), &output.stderr) {
        Some(message) => Err(message),
        None => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
    }
}

/// Whether the picture is on a screen plugged in and not on the laptop panel.
pub static ON_TV: AtomicBool = AtomicBool::new(false);

/// Sets the mode, and sends the sound along with the picture.
fn show_on(output: &str, mode: &Mode, text: &str) -> Result<(), String> {
    xrandr(&args(output, mode, text))?;
    ON_TV.store(!panel(output), Ordering::Relaxed);
    crate::sound::follow(!panel(output));
    Ok(())
}

/// Sets the mode `chosen` gives, with the choice saved in Settings. The error is
/// the message to show.
pub fn apply() -> Result<(), String> {
    let saved = load(crate::config_dir().as_deref());
    let text = xrandr(&["--query"])?;
    let (name, mode) = chosen(&parse(&text), &saved).ok_or_else(|| t("display.none").to_owned())?;
    show_on(&name, &mode, &text)
}

/// Follows the cables while PC TV runs: without the TV the picture moves to the
/// laptop panel, and back when the TV returns, as `apply` picks them. Changes
/// of modes, our own too, come as the same event and plug nothing in or out.
pub fn watch(window: &MenuWindow) {
    let weak = window.as_weak();
    let plugged = || -> Option<Vec<String>> {
        let outputs = parse(&xrandr(&["--query"]).ok()?);
        Some(outputs.into_iter().map(|o| o.name).collect())
    };
    let follow = move || -> Result<(), Box<dyn std::error::Error>> {
        let (x, screen) = x11rb::connect(None)?;
        let root = x.setup().roots[screen].root;
        x.randr_select_input(root, NotifyMask::OUTPUT_CHANGE)?
            .check()?;
        let mut before = plugged();
        loop {
            x.wait_for_event()?;
            // A plug bounces, so this waits until it sits.
            thread::sleep(Duration::from_secs(1));
            while x.poll_for_event()?.is_some() {}
            let now = plugged();
            // Without any screen, such as a desktop's TV turned off, the mode
            // is set when one is back.
            if now == before && now.iter().flatten().any(|o| !panel(o)) {
                // A TV switched over to this input may let go for a moment only.
                weak.upgrade_in_event_loop(|window| crate::sleep::replugged(&window, true))?;
            }
            if now == before || now.as_ref().is_none_or(Vec::is_empty) {
                before = now.or(before.take());
                continue;
            }
            let old = before.unwrap_or_default();
            let mut new = now.iter().flatten();
            let tv_back = new.any(|o| !panel(o) && !old.contains(o));
            before = now;
            weak.upgrade_in_event_loop(move |window| replugged(&window, tv_back))?;
        }
    };
    thread::spawn(move || {
        if let Err(error) = follow() {
            eprintln!("PC TV does not follow the screens plugged in: {error}");
        }
    });
}

/// Sets the mode for the screens plugged in now. A question still open ends
/// unanswered, as the mode to go back to may belong to a screen that is gone.
fn replugged(window: &MenuWindow, tv_back: bool) {
    if !tv_back {
        crate::sleep::settle();
    }
    window.global::<Screen>().set_left(0);
    ASKED.take();
    refocus(window);
    let weak = window.as_weak();
    let language = crate::i18n::current();
    thread::spawn(move || {
        crate::i18n::use_language(language);
        let result = apply();
        let mode = in_use();
        let _ = weak.upgrade_in_event_loop(move |window| {
            // The question after quick restarts may still be open.
            if let Some(mode) = mode {
                window.global::<Ui>().set_recovery_mode(mode.into());
            }
            if let Err(message) = result {
                window.set_message(message.into());
            }
            window.global::<Screen>().invoke_refresh();
            crate::sleep::replugged(&window, tv_back);
        });
    });
}

/// The way out of a mode the TV cannot show, where the screen stays black and
/// Settings cannot be seen: three restarts in a row, each start less than
/// `QUICK` seconds after the one before, go back to the default mode.
const QUICK: u64 = 180;
const RESTARTS: usize = 3;

/// How many starts came less than `QUICK` seconds after the start before,
/// counted back from the last. Lines are `<boot id> <unix seconds>`; others
/// are skipped. A clock set back ends the count.
fn quick_restarts(starts: &str) -> usize {
    let times: Vec<u64> = starts
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1)?.parse().ok())
        .collect();
    let quick = |w: &&[u64]| w[1] >= w[0] && w[1] - w[0] < QUICK;
    times.windows(2).rev().take_while(quick).count()
}

/// Adds this boot to `starts` in `dir`, keeping the last four, and gives the
/// quick restarts it ends. A menu started again in the same boot adds nothing
/// and gives 0. An unreadable file starts over.
fn record(dir: &Path, boot: &str, now: u64) -> io::Result<usize> {
    let text = fs::read_to_string(dir.join("starts")).unwrap_or_default();
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.last().and_then(|l| l.split_whitespace().next()) == Some(boot) {
        return Ok(0);
    }
    let line = format!("{boot} {now}");
    lines.push(&line);
    let text = lines[lines.len().saturating_sub(RESTARTS + 1)..].join("\n") + "\n";
    fs::create_dir_all(dir)?;
    let file = tempfile::NamedTempFile::new_in(dir)?;
    fs::write(file.path(), &text)?;
    file.as_file().sync_all()?;
    file.persist(dir.join("starts"))?;
    Ok(quick_restarts(&text))
}

/// Counts this start. After `RESTARTS` quick restarts with a mode remembered,
/// it forgets all remembered modes, so that `apply` sets the default one, and
/// the starts, so that the next start counts from 1. True asks whether to keep
/// the default. Without a mode remembered there is nothing to undo, and only
/// starts with a mode remembered count, so earlier ones can't add to them.
pub fn recover() -> bool {
    let Some(dir) = crate::config_dir() else {
        return false;
    };
    if load(Some(&dir)).modes.is_empty() {
        let _ = fs::remove_file(dir.join("starts"));
        return false;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let restarts = fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .and_then(|boot| record(&dir, boot.trim(), now.unwrap_or_default().as_secs()));
    match restarts {
        Ok(n) if n >= RESTARTS => {}
        Ok(_) => return false,
        Err(error) => {
            eprintln!("PC TV could not count the starts: {error}");
            return false;
        }
    }
    // The modes of all screens go, not only the chosen one's: the simplest
    // safe rule, and Keep in Settings remembers a mode again.
    for file in ["starts", "display.json"] {
        if let Err(error) = fs::remove_file(dir.join(file)) {
            eprintln!("PC TV could not remove {file}: {error}");
            return false;
        }
    }
    true
}

/// The mode on the screen now, for the question after `recover`. It is not
/// always Full HD, as `best` gives a smaller screen its own best mode. Without
/// one there is nothing to ask about, and `apply` has said what went wrong.
pub fn in_use() -> Option<String> {
    called(&parse(&xrandr(&["--query"]).ok()?))
}

/// "Full HD", or the size as Settings lists it.
fn called(outputs: &[Output]) -> Option<String> {
    let mode = outputs.iter().flat_map(|o| &o.modes).find(|m| m.current)?;
    let full_hd = (mode.width, mode.height) == LIMIT;
    Some(if full_hd {
        "Full HD".into()
    } else {
        mode.size()
    })
}

/// `display.json` in `dir`. A missing or unreadable file chooses nothing.
fn load(dir: Option<&Path>) -> Saved {
    let data = dir.and_then(|dir| fs::read(dir.join("display.json")).ok());
    serde_json::from_slice(&data.unwrap_or_default()).unwrap_or_default()
}

/// Keep: the mode becomes the choice and the one remembered for `output`,
/// beside those of the other screens. The laptop panel `alone`, with the TV
/// unplugged, was not chosen over it and gives way when the TV is back. The
/// file is replaced in one step.
fn remember(dir: &Path, output: &str, size: &str, rate: &str, alone: bool) -> io::Result<()> {
    let (mut saved, mode) = (load(Some(dir)), (size.into(), rate.into()));
    saved.modes.insert(output.into(), mode);
    if !(alone && panel(output)) {
        saved.output = output.into();
    }
    fs::create_dir_all(dir)?;
    let file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&file, &saved)?;
    file.as_file().sync_all()?;
    file.persist(dir.join("display.json"))?;
    Ok(())
}

/// The mode OK sets on screen `name`: the rate chosen, the rate nearest 60 Hz
/// of the resolution chosen, or for the screen itself the mode remembered for
/// it, otherwise its best.
fn wanted(outputs: &[Output], saved: &Saved, name: &str, size: &str, rate: &str) -> Option<Mode> {
    let output = outputs.iter().find(|o| o.name == name)?;
    let (size, rate) = match saved.modes.get(name) {
        Some((s, r)) if size.is_empty() => (s.as_str(), r.as_str()),
        _ => (size, rate),
    };
    let fits = |m: &&Mode| m.size() == size;
    let same: Vec<_> = output.modes.iter().filter(fits).cloned().collect();
    let mode = same.iter().find(|m| m.rate == rate).or_else(|| best(&same));
    mode.or_else(|| best(&output.modes)).cloned()
}

/// Sets the mode `wanted` gives, and gives it and the mode in use before, each
/// as output, size and rate. Without a mode in use to go back to, nothing is set.
fn change(name: &str, size: &str, rate: &str) -> Result<[[String; 3]; 2], String> {
    let text = xrandr(&["--query"])?;
    let outputs = parse(&text);
    let saved = load(crate::config_dir().as_deref());
    let mode = wanted(&outputs, &saved, name, size, rate);
    let before = outputs
        .iter()
        .find_map(|o| Some((o.name.clone(), o.modes.iter().find(|m| m.current)?)));
    let (Some(mode), Some((old, before))) = (mode, before) else {
        return Err(t("display.unlisted").into());
    };
    show_on(name, &mode, &text)?;
    Ok([
        [name.into(), mode.size(), mode.rate],
        [old, before.size(), before.rate.clone()],
    ])
}

/// Focus ids of the lists in Settings → Display, from left to right.
// ponytail: room for 20 screens and 70 resolutions, more ids if one lists more.
const OUTPUTS: i32 = 10;
const SIZES: i32 = 30;
const RATES: i32 = 100;

thread_local! {
    /// While Keep or Go back is asked, for 15 seconds: the mode set and the one before.
    static ASKED: RefCell<[[String; 3]; 2]> = Default::default();
}

/// A screen as Settings lists it: each resolution once, largest first, its
/// rates fastest first, and the mode in use marked.
fn row(output: &Output) -> ScreenOutput {
    let mut sizes: Vec<_> = output.modes.iter().map(|m| (m.width, m.height)).collect();
    sizes.sort_by_key(|&(w, h)| std::cmp::Reverse((w * h, w)));
    sizes.dedup();
    let in_use = output.modes.iter().find(|m| m.current);
    let sizes: Vec<_> = sizes
        .into_iter()
        .map(|(width, height)| {
            let same = |m: &&Mode| (m.width, m.height) == (width, height);
            let mut rates: Vec<&str> = output.modes.iter().filter(same).map(|m| &*m.rate).collect();
            let hz = |rate: &&str| rate.parse::<f64>().unwrap_or(0.);
            rates.sort_by(|a, b| hz(b).total_cmp(&hz(a)));
            rates.dedup();
            let current = in_use
                .filter(same)
                .and_then(|m| rates.iter().position(|r| *r == m.rate));
            let rates: Vec<_> = rates.into_iter().map(SharedString::from).collect();
            ScreenSize {
                caption: format!("{width}x{height}").into(),
                slow: width > LIMIT.0 || height > LIMIT.1,
                current: current.map_or(-1, |i| i as i32),
                rates: ModelRc::from(rates.as_slice()),
            }
        })
        .collect();
    let current = sizes.iter().position(|s| s.current >= 0);
    ScreenOutput {
        name: output.name.as_str().into(),
        panel: panel(&output.name),
        current: current.map_or(-1, |i| i as i32),
        sizes: ModelRc::from(sizes.as_slice()),
    }
}

/// Screens plugged in come before the laptop panel. The first is shown, at
/// the resolution in use or its largest.
fn show(screen: &Screen, outputs: &[Output]) {
    let mut rows: Vec<_> = outputs.iter().map(row).collect();
    rows.sort_by_key(|o| o.panel);
    screen.set_size(rows.first().map_or(0, |o| o.current.max(0)));
    screen.set_output(0);
    screen.set_outputs(ModelRc::from(rows.as_slice()));
}

/// The design preview shows the sample below. Otherwise opening Settings →
/// Display lists the screens on another thread, except under WSL, where the
/// Windows desktop sets the mode.
pub fn attach(window: &MenuWindow) {
    let screen = window.global::<Screen>();
    // Every second from the window's timer, on any page, while asked.
    let weak = window.as_weak();
    screen.on_tick(move || {
        let window = weak.unwrap();
        let screen = window.global::<Screen>();
        screen.set_left(screen.get_left() - 1);
        if screen.get_left() <= 0 {
            answer(&window, false);
        }
    });
    if window.global::<Ui>().get_demo() {
        return show(&screen, &parse(LAPTOP));
    }
    let weak = window.as_weak();
    screen.on_refresh(move || {
        let window = weak.unwrap();
        let screen = window.global::<Screen>();
        if screen.get_busy() || screen.get_left() > 0 || window.global::<Net>().get_host() {
            return;
        }
        screen.set_busy(true);
        screen.set_note("".into());
        screen.set_outputs(ModelRc::default());
        let weak = window.as_weak();
        let language = crate::i18n::current();
        thread::spawn(move || {
            crate::i18n::use_language(language);
            let listed = xrandr(&["--query"]).map(|text| parse(&text));
            let _ = weak.upgrade_in_event_loop(move |window| {
                let screen = window.global::<Screen>();
                screen.set_busy(false);
                match listed {
                    Ok(outputs) if !outputs.is_empty() => show(&screen, &outputs),
                    Ok(_) => screen.set_note(t("display.none").into()),
                    Err(message) => screen.set_note(message.into()),
                }
            });
        });
    });
}

/// Up and down move in a list, left and right between the screens, the
/// resolutions and the rates, onto the row shown or in use.
pub fn navigate(window: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let screen = window.global::<Screen>();
    // Keep and Go back while asked, Display left of them.
    if screen.get_left() > 0 {
        return (id + dx).clamp(Section::Display, OUTPUTS + 1);
    }
    let (outputs, shown) = (screen.get_outputs(), screen.get_output());
    let output = outputs.row_data(shown as usize).unwrap_or_default();
    let size = output.sizes.row_data(screen.get_size() as usize);
    let size = size.unwrap_or_default();
    // From left to right: the first id, the rows and the row moved onto.
    let columns = [
        (OUTPUTS, outputs.row_count(), shown),
        (SIZES, output.sizes.row_count(), screen.get_size()),
        (RATES, size.rates.row_count(), size.current.max(0)),
    ];
    let column = i32::from(id >= SIZES) + i32::from(id >= RATES);
    let next = match columns.get((column + dx) as usize) {
        _ if column + dx < 0 => return Section::Display,
        Some(&(first, count, row)) if dx != 0 && count > 0 => first + row,
        _ => {
            let (first, count, _) = columns[column as usize];
            (id + dy).clamp(first, first + (count as i32 - 1).max(0))
        }
    };
    select(window, next);
    next
}

/// OK sets the mode `wanted` gives for the row and asks Keep (10) or Go back
/// (11), which OK then answers.
pub fn activate(window: &MenuWindow, id: i32) {
    let screen = window.global::<Screen>();
    if screen.get_left() > 0 {
        return answer(window, id == OUTPUTS);
    }
    select(window, id);
    let (outputs, shown) = (screen.get_outputs(), screen.get_output());
    let output = outputs.row_data(shown as usize).unwrap_or_default();
    let size = output.sizes.row_data(screen.get_size() as usize);
    let size = size.unwrap_or_default();
    // What the row does not choose stays empty for `wanted`.
    let rate = size.rates.row_data((id - RATES) as usize);
    let rate = rate.unwrap_or_default().into();
    let size = if id < SIZES { "".into() } else { size.caption };
    if !screen.get_busy() && !output.name.is_empty() {
        set(window, [output.name.into(), size.into(), rate], false);
    }
}

/// Sets the mode with `change` on another thread, then asks Keep or Go back.
/// Going `back`, it says how that went instead. The design preview pretends.
fn set(window: &MenuWindow, [name, size, rate]: [String; 3], back: bool) {
    let screen = window.global::<Screen>();
    screen.set_note("".into());
    if window.global::<Ui>().get_demo() {
        return done(window, Ok(Default::default()), back);
    }
    screen.set_busy(true);
    let weak = window.as_weak();
    let language = crate::i18n::current();
    thread::spawn(move || {
        crate::i18n::use_language(language);
        let result = change(&name, &size, &rate);
        let _ = weak.upgrade_in_event_loop(move |window| done(&window, result, back));
    });
}

fn done(window: &MenuWindow, result: Result<[[String; 3]; 2], String>, back: bool) {
    let screen = window.global::<Screen>();
    screen.set_busy(false);
    match result {
        Ok(asked) if !back => {
            ASKED.set(asked);
            screen.set_left(15);
            refocus(window);
        }
        Err(message) if !back => screen.set_note(message.into()),
        // The window's message, as Settings may have been left meanwhile.
        went => {
            let message = went.err();
            window.set_message(message.as_deref().unwrap_or(t("display.restored")).into());
            screen.invoke_refresh();
        }
    }
}

/// Keep remembers the mode set for its screen. Go back, or no answer in time,
/// sets the mode before again.
fn answer(window: &MenuWindow, keep: bool) {
    window.global::<Screen>().set_left(0);
    refocus(window);
    let [[name, size, rate], before] = ASKED.take();
    if !keep {
        return set(window, before, true);
    }
    // A plug in or out would have ended the question, so the list is current.
    let alone = window.global::<Screen>().get_outputs().row_count() < 2;
    let kept = |dir: std::path::PathBuf| remember(&dir, &name, &size, &rate, alone).is_ok();
    let saved = window.global::<Ui>().get_demo() || crate::config_dir().is_some_and(kept);
    if !saved {
        window.set_message(t("settings.save_error").into());
    }
    window.global::<Screen>().invoke_refresh();
}

/// The focus goes to Go back, so that an OK on a screen that shows nothing
/// does not keep its mode, or after the answer to the first screen, unless it
/// left the section.
fn refocus(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    if ui.get_page() == Page::Settings
        && ui.get_section() == Section::Display
        && ui.get_focus_id() >= OUTPUTS
    {
        let asked = window.global::<Screen>().get_left() > 0;
        ui.set_focus_id(OUTPUTS + i32::from(asked));
        select(window, OUTPUTS);
    }
}

/// The focus on a screen shows its resolutions, and on a resolution its rates.
pub fn select(window: &MenuWindow, id: i32) {
    let screen = window.global::<Screen>();
    if (SIZES..RATES).contains(&id) {
        screen.set_size(id - SIZES);
    } else if id < SIZES
        && id - OUTPUTS != screen.get_output()
        && let Some(output) = screen.get_outputs().row_data((id - OUTPUTS) as usize)
    {
        screen.set_size(output.current.max(0));
        screen.set_output(id - OUTPUTS);
    }
}

/// A laptop with a 4K TV on HDMI, for the design preview and the tests.
const LAPTOP: &str = "\
Screen 0: minimum 320 x 200, current 5760 x 2160, maximum 16384 x 16384
eDP-1 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 344mm x 194mm
   1920x1080     60.00*+  59.97    59.96    59.93
HDMI-1 connected 3840x2160+1920+0 (normal left inverted right x axis y axis) 1600mm x 900mm
   3840x2160     60.00 +  50.00    30.00    25.00    24.00
   2560x1440     59.95
   1920x1080     60.00    50.00    59.94    30.00
   1280x720      60.00    50.00    59.94
DP-1 disconnected (normal left inverted right x axis y axis)
";

#[cfg(test)]
mod tests {
    use super::*;

    // The session added `pctv` because the driver does not list 1920x1080.
    const VIRTUALBOX: &str = "\
Virtual-1 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 0mm x 0mm
   800x600       60.00 +
   1920x1440     60.00
   1024x768      60.00
   pctv          59.96*
Virtual-2 disconnected (normal left inverted right x axis y axis)
Virtual-3 disconnected (normal left inverted right x axis y axis)
Virtual-4 disconnected (normal left inverted right x axis y axis)
Virtual-5 disconnected (normal left inverted right x axis y axis)
Virtual-6 disconnected (normal left inverted right x axis y axis)
Virtual-7 disconnected (normal left inverted right x axis y axis)
Virtual-8 disconnected (normal left inverted right x axis y axis)
";

    const WSLG: &str = "\
XWAYLAND0 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 340mm x 190mm
   1920x1080     59.96*+
   1280x720      59.86
";

    // A 4K TV on HDMI 1.4, which prefers 30 Hz and was left at 50 Hz.
    const TV_AT_30: &str = "\
HDMI-2 connected 1920x1080+0+0 (normal left inverted right x axis y axis) 1210mm x 680mm
   3840x2160     30.00 +  25.00    24.00
   1920x1080     50.00*   60.00    59.94
   1920x1080i    60.00    50.00    59.94
   1920x1080_60.00  59.96
";

    fn picked(text: &str, saved: Option<(&str, &str, &str)>) -> String {
        let (output, mode) = pick(&parse(text), saved).unwrap();
        format!("{output} {} {}", mode.size(), mode.rate)
    }

    fn started(text: &str, saved: &Saved) -> String {
        let (output, mode) = chosen(&parse(text), saved).unwrap();
        format!("{output} {} {}", mode.size(), mode.rate)
    }

    fn set(text: &str) -> String {
        let (output, mode) = pick(&parse(text), None).unwrap();
        args(&output, &mode, text).join(" ")
    }

    #[test]
    fn display_tv_before_the_panel_and_at_most_full_hd() {
        assert_eq!(picked(LAPTOP, None), "HDMI-1 1920x1080 60.00");
        let saved = Some(("HDMI-1", "2560x1440", "59.95"));
        assert_eq!(picked(LAPTOP, saved), "HDMI-1 2560x1440 59.95");
        // A saved mode no longer listed, and a saved screen unplugged.
        let saved = Some(("eDP-1", "1366x768", "60.00"));
        assert_eq!(picked(LAPTOP, saved), "eDP-1 1920x1080 60.00");
        let saved = Some(("DP-1", "2560x1440", "59.95"));
        assert_eq!(picked(LAPTOP, saved), "HDMI-1 1920x1080 60.00");
        assert_eq!(
            set(LAPTOP),
            "--output HDMI-1 --mode 1920x1080 --rate 60.00 --pos 0x0 --primary --output eDP-1 --off"
        );
    }

    #[test]
    fn display_unplugged_tv_is_turned_off_for_the_panel() {
        // xrandr keeps the mode of the TV that was just unplugged.
        let unplugged = "\
Screen 0: minimum 320 x 200, current 1920 x 1080, maximum 16384 x 16384
eDP-1 connected (normal left inverted right x axis y axis)
   1366x768      60.00 +  40.00
HDMI-1 disconnected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 0mm x 0mm
   1920x1080 (0x4b) 148.500MHz +HSync +VSync
DP-1 disconnected (normal left inverted right x axis y axis)
";
        assert_eq!(
            set(unplugged),
            "--output eDP-1 --mode 1366x768 --rate 60.00 --pos 0x0 --primary --output HDMI-1 --off"
        );
        // The saved TV gives way to the panel while it is away.
        let saved = Some(("HDMI-1", "1920x1080", "60.00"));
        assert_eq!(picked(unplugged, saved), "eDP-1 1366x768 60.00");
    }

    #[test]
    fn display_marks_and_skipped_modes() {
        let tv = parse(TV_AT_30);
        let modes = &tv[0].modes;
        assert_eq!(modes.len(), 6);
        assert!(modes[0].preferred && !modes[0].current && !modes[1].preferred);
        assert!(modes[3].current && !modes[3].preferred && modes[3].rate == "50.00");
        assert_eq!(picked(TV_AT_30, None), "HDMI-2 1920x1080 60.00");
        let wslg = parse(WSLG);
        assert!(wslg[0].modes[0].current && wslg[0].modes[0].preferred);
        assert_eq!(picked(WSLG, None), "XWAYLAND0 1920x1080 59.96");
    }

    #[test]
    fn display_virtual_machine_and_no_screen() {
        let vm = parse(VIRTUALBOX);
        assert_eq!((vm.len(), vm[0].modes.len()), (1, 3));
        assert!(!vm[0].modes.iter().any(|m| m.current));
        assert_eq!(picked(VIRTUALBOX, None), "Virtual-1 800x600 60.00");
        assert!(parse("DP-1 disconnected (normal left)\n   1920x1080     60.00*").is_empty());
        assert!(pick(&[], None).is_none());
    }

    #[test]
    fn display_saved_choice_and_failures() {
        let dir = tempfile::tempdir().unwrap();
        let start = |data: &str| {
            fs::write(dir.path().join("display.json"), data).unwrap();
            started(LAPTOP, &load(Some(dir.path())))
        };
        let data = r#"{"output": "HDMI-1", "modes": {"HDMI-1": ["2560x1440", "59.95"]}}"#;
        assert_eq!(start(data), "HDMI-1 2560x1440 59.95");
        // An output chosen without a mode keeps its best one.
        assert_eq!(start(r#"{"output": "eDP-1"}"#), "eDP-1 1920x1080 60.00");
        // One that cannot be read, or no file.
        for data in ["", r#"{"output": 1}"#] {
            assert_eq!(start(data), "HDMI-1 1920x1080 60.00");
        }
        assert!(load(Some(&dir.path().join("none"))).output.is_empty());
        assert!(failure(Some(0), b"warning: output DP-1 not found; ignoring").is_none());
        assert_eq!(failure(Some(124), b""), Some(t("display.timeout").into()));
        assert_eq!(failure(Some(127), b""), Some(t("display.missing").into()));
        let error = failure(Some(1), b"Can't open display \nmore");
        assert_eq!(
            error,
            Some(t("display.failed").replace("{error}", "Can't open display "))
        );
    }

    #[test]
    fn display_three_quick_restarts() {
        // Four starts, each less than three minutes after the one before.
        assert_eq!(quick_restarts("a 1000\nb 1100\nc 1279\nd 1400\n"), 3);
        // A gap of three minutes, a clock set back, fewer starts, other lines.
        assert_eq!(quick_restarts("a 1000\nb 1180\nc 1200\nd 1300\n"), 2);
        assert_eq!(quick_restarts("a 1000\nb 900\nc 1000\n"), 1);
        assert_eq!(quick_restarts("a 1000\nb 1100\n"), 1);
        assert_eq!(quick_restarts(""), 0);
        let other = "a 1000\nnoise\nb x\n\nc 1100\nd 1200\ne 1300";
        assert_eq!(quick_restarts(other), 3);
        // The same boot twice is one start, and the last four are kept.
        let dir = tempfile::tempdir().unwrap();
        let start = |boot, now| record(dir.path(), boot, now).unwrap();
        assert_eq!((start("a", 10), start("a", 20), start("b", 30)), (0, 0, 1));
        assert_eq!((start("c", 40), start("c", 50), start("d", 60)), (2, 0, 3));
        assert_eq!(start("e", 500), 0);
        let kept = fs::read_to_string(dir.path().join("starts")).unwrap();
        assert_eq!(kept, "b 30\nc 40\nd 60\ne 500\n");
    }

    #[test]
    fn display_question_names_the_mode_in_use() {
        assert_eq!(called(&parse(LAPTOP)).as_deref(), Some("Full HD"));
        let small = "Virtual-1 connected primary 1280x800+0+0 (normal)
   1280x800      59.81*+
   1024x768      60.00
";
        assert_eq!(called(&parse(small)).as_deref(), Some("1280x800"));
        // The mode is one xrandr's list does not name by its size, or none.
        assert_eq!(called(&parse(VIRTUALBOX)), None);
        assert_eq!(called(&[]), None);
    }

    #[test]
    fn display_what_ok_sets_and_keep_remembers() {
        let (outputs, tv) = (parse(LAPTOP), "HDMI-1");
        let set = |saved: &Saved, name: &str, size: &str, rate: &str| {
            let mode = wanted(&outputs, saved, name, size, rate);
            mode.map_or("none".into(), |m| m.size() + " " + &m.rate)
        };
        // A rate, a resolution's rate nearest 60 Hz, a screen's best mode.
        let none = Saved::default();
        assert_eq!(set(&none, tv, "3840x2160", "30.00"), "3840x2160 30.00");
        assert_eq!(set(&none, tv, "3840x2160", ""), "3840x2160 60.00");
        assert_eq!(set(&none, tv, "", ""), "1920x1080 60.00");
        assert_eq!(set(&none, "DP-1", "", ""), "none");
        // Keep adds to the modes of other screens, also over a broken file.
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("display.json"), "{").unwrap();
        remember(dir.path(), "eDP-1", "1920x1080", "59.97", false).unwrap();
        remember(dir.path(), tv, "2560x1440", "59.95", false).unwrap();
        let saved = load(Some(dir.path()));
        assert_eq!(saved.output, tv);
        assert_eq!(set(&saved, "eDP-1", "", ""), "1920x1080 59.97");
        assert_eq!(set(&saved, tv, "", ""), "2560x1440 59.95");
        assert_eq!(set(&saved, tv, "1280x720", ""), "1280x720 60.00");
    }

    #[test]
    fn display_panel_kept_without_the_tv_gives_way_to_it() {
        // The laptop alone, as the TV's lines come last.
        let alone = LAPTOP.split("HDMI-1").next().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let keep = |output, size, rate, alone| {
            remember(dir.path(), output, size, rate, alone).unwrap();
            load(Some(dir.path()))
        };
        // Nothing chosen before, then a TV with a mode of its own.
        let saved = keep("eDP-1", "1920x1080", "59.97", true);
        assert_eq!(started(alone, &saved), "eDP-1 1920x1080 59.97");
        assert_eq!(started(LAPTOP, &saved), "HDMI-1 1920x1080 60.00");
        keep("HDMI-1", "2560x1440", "59.95", false);
        let saved = keep("eDP-1", "1920x1080", "59.96", true);
        assert_eq!(started(alone, &saved), "eDP-1 1920x1080 59.96");
        assert_eq!(started(LAPTOP, &saved), "HDMI-1 2560x1440 59.95");
        // Chosen while the TV is connected, the panel stays.
        let saved = keep("eDP-1", "1920x1080", "59.96", false);
        assert_eq!(started(LAPTOP, &saved), "eDP-1 1920x1080 59.96");
        // A TV kept as the only screen is the choice, as a desktop has no panel.
        assert_eq!(keep("HDMI-1", "1280x720", "60.00", true).output, "HDMI-1");
    }
}
