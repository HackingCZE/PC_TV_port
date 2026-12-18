//! Screens and their modes as xrandr lists them, the mode set at the start,
//! and Settings → Display.
use crate::i18n::t;
use crate::{MenuWindow, Net, Screen, ScreenOutput, ScreenSize, Ui};
use serde::Deserialize;
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::{collections::BTreeMap, ffi::OsStr, fs, process::Command, process::Stdio, thread};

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

/// xrandr arguments that set `mode` on `output` and turn the other connected
/// outputs off, so that choosing the TV turns the laptop panel off.
pub fn args(output: &str, mode: &Mode, outputs: &[Output]) -> Vec<String> {
    let size = mode.size();
    let mut args = vec!["--output", output, "--mode", &size, "--rate", &mode.rate];
    args.extend(["--pos", "0x0", "--primary"]);
    for other in outputs.iter().filter(|o| o.name != output) {
        args.extend(["--output", &other.name, "--off"]);
    }
    args.into_iter().map(String::from).collect()
}

/// The choice made in Settings, in `display.json` of the configuration folder:
/// `{"output": "HDMI-1", "modes": {"HDMI-1": ["2560x1440", "59.95"]}}`.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Saved {
    output: String,
    modes: BTreeMap<String, (String, String)>,
}

/// The chosen output with its size and rate, as `pick` takes them. A missing
/// or unreadable file chooses nothing.
fn saved(data: &[u8]) -> (String, String, String) {
    let saved: Saved = serde_json::from_slice(data).unwrap_or_default();
    let (size, rate) = saved.modes.get(&saved.output).cloned().unwrap_or_default();
    (saved.output, size, rate)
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

/// Sets the mode `pick` gives, with the choice saved in Settings. The error is
/// the message to show.
pub fn apply() -> Result<(), String> {
    let data = crate::config_dir()
        .and_then(|dir| fs::read(dir.join("display.json")).ok())
        .unwrap_or_default();
    let (output, size, rate) = saved(&data);
    let outputs = parse(&xrandr(&["--query"])?);
    let (name, mode) = pick(&outputs, Some((&output, &size, &rate)))
        .ok_or_else(|| t("display.none").to_owned())?;
    xrandr(&args(&name, &mode, &outputs)).map(drop)
}

/// Focus ids of the lists in Settings → Display, from left to right.
// ponytail: room for 20 screens and 70 resolutions, more ids if one lists more.
const OUTPUTS: i32 = 10;
const SIZES: i32 = 30;
const RATES: i32 = 100;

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
    if window.global::<Ui>().get_demo() {
        return show(&screen, &parse(LAPTOP));
    }
    let weak = window.as_weak();
    screen.on_refresh(move || {
        let window = weak.unwrap();
        let screen = window.global::<Screen>();
        if screen.get_busy() || window.global::<Net>().get_host() {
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
        _ if column + dx < 0 => return 9,
        Some(&(first, count, row)) if dx != 0 && count > 0 => first + row,
        _ => {
            let (first, count, _) = columns[column as usize];
            (id + dy).clamp(first, first + (count as i32 - 1).max(0))
        }
    };
    activate(window, next);
    next
}

/// The focus or OK on a screen shows its resolutions, and on a resolution its
/// rates. Choosing a mode comes later.
pub fn activate(window: &MenuWindow, id: i32) {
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
        let outputs = parse(LAPTOP);
        let (output, mode) = pick(&outputs, None).unwrap();
        assert_eq!(
            args(&output, &mode, &outputs).join(" "),
            "--output HDMI-1 --mode 1920x1080 --rate 60.00 --pos 0x0 --primary --output eDP-1 --off"
        );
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
        let data = br#"{"output": "HDMI-1", "modes": {"HDMI-1": ["2560x1440", "59.95"]}}"#;
        let (output, size, rate) = saved(data);
        assert_eq!(
            picked(LAPTOP, Some((&output, &size, &rate))),
            "HDMI-1 2560x1440 59.95"
        );
        // An output chosen without a mode keeps its best one.
        let (output, size, rate) = saved(br#"{"output": "eDP-1"}"#);
        assert_eq!(
            picked(LAPTOP, Some((&output, &size, &rate))),
            "eDP-1 1920x1080 60.00"
        );
        // No file, or one that cannot be read.
        assert_eq!(saved(b""), Default::default());
        assert_eq!(saved(br#"{"output": 1}"#), Default::default());
        assert!(failure(Some(0), b"warning: output DP-1 not found; ignoring").is_none());
        assert_eq!(failure(Some(124), b""), Some(t("display.timeout").into()));
        assert_eq!(failure(Some(127), b""), Some(t("display.missing").into()));
        let error = failure(Some(1), b"Can't open display \nmore");
        assert_eq!(
            error,
            Some(t("display.failed").replace("{error}", "Can't open display "))
        );
    }
}
