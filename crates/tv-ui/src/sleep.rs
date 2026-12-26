use crate::{Media, MenuWindow, Net, Page, Ui, Web, t};
use slint::{
    ComponentHandle,
    winit_030::{WinitWindowAccessor, winit::event::WindowEvent},
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::{
    cell::Cell,
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};

/// Whether the sleep screen covers the menu, for the phone's page, which is
/// answered on other threads.
pub static ASLEEP: AtomicBool = AtomicBool::new(false);

/// When standby turned the screen off, or a screen was unplugged after that.
static DARK: Mutex<Option<Instant>> = Mutex::new(None);

/// How long a TV's answer to the lost picture is not taken for its return.
const SETTLE: Duration = Duration::from_secs(10);

fn dark() -> Option<Instant> {
    *DARK.lock().unwrap()
}

/// Moving the mouse wakes from standby. Another mode moves the pointer as well,
/// so it does not count right after a change of the screen.
fn moved_wakes() -> bool {
    dark().is_some_and(|since| since.elapsed() > Duration::from_secs(3))
}

/// A screen goes away: what it causes is not the user or a TV that returns.
pub fn settle() {
    if let Some(since) = DARK.lock().unwrap().as_mut() {
        *since = Instant::now();
    }
}

pub const DELAYS: [i32; 5] = [300, 900, 1800, 3600, 0];

pub fn set_delay(ui: &Ui, seconds: i32) {
    let seconds = seconds.clamp(0, 86399);
    ui.set_seconds(seconds);
    ui.set_sleep_index(
        DELAYS
            .iter()
            .position(|v| *v == seconds)
            .map_or(-1, |i| i as i32),
    );
}

fn remaining(delay: i32, elapsed: u64) -> Option<i32> {
    if delay <= 0 {
        return None;
    }
    let left = (delay as u64).saturating_sub(elapsed);
    (left == 0 || (delay > 30 && left <= 30)).then_some(left as i32)
}

/// Seconds since boot, read from /proc/uptime. Unlike `Instant` it counts the
/// time spent suspended or hibernated.
fn uptime() -> Option<f64> {
    let text = std::fs::read_to_string("/proc/uptime").ok()?;
    text.split_whitespace().next()?.parse().ok()
}

/// Whether the system slept between two idle ticks: the uptime went on more
/// than two seconds further than `Instant`.
fn resumed(before: (Option<f64>, Instant), now: (Option<f64>, Instant)) -> bool {
    let clock = now.1.duration_since(before.1).as_secs_f64();
    match (before.0, now.0) {
        (Some(before), Some(now)) => now - before - clock > 2.0,
        _ => false,
    }
}

pub(crate) fn blocked(menu: &MenuWindow) -> bool {
    let ui = menu.global::<Ui>();
    let net = menu.global::<Net>();
    // Files are being copied, moved or deleted, on whatever page.
    if menu.global::<Media>().get_busy() {
        return true;
    }
    if ui.get_terminal_open() || ui.get_ssh_busy() || ui.get_updating() {
        return true;
    }
    // A program that never opens a window leaves the menu in front.
    if ui.get_app_front() && !crate::apps::menu_in_front(menu) {
        return true;
    }
    if menu.global::<crate::Apps>().get_working() {
        return true;
    }
    match ui.get_page() {
        Page::Photos | Page::Video => ui.get_playing(),
        Page::Browser => menu.global::<Web>().get_playing(),
        Page::Connection => net.get_busy(),
        _ => net.get_testing(),
    }
}

pub fn attach(menu: &MenuWindow) {
    let ui = menu.global::<Ui>();
    let last = Rc::new(Cell::new(Instant::now()));
    let clock = last.clone();
    let weak = menu.as_weak();
    ui.on_activity(move || {
        clock.set(Instant::now());
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        if ui.get_asleep() || ui.get_countdown() > 0 {
            crate::power_button::woke();
        }
        ui.set_countdown(0);
        // Every wake passes here: a refused hibernate and the first input
        // after a real one. vmwgfx drops the host pointer image when a refused
        // hibernate re-initialises the device, and X sends the image again
        // only when the window's cursor changes. winit sends and flushes one
        // request per call, so hiding and showing in a row reaches the server
        // as two changes. Nothing sleeps under WSL, so it is skipped there.
        let woke = ui.get_asleep();
        if woke && !menu.global::<Net>().get_host() {
            menu.window().with_winit_window(|window| {
                window.set_cursor_visible(false);
                window.set_cursor_visible(true);
            });
        }
        ui.set_asleep(false);
        ASLEEP.store(false, Ordering::Relaxed);
        if DARK.lock().unwrap().take().is_some() {
            screen("on");
        }
        if woke {
            crate::power::ended();
            crate::updates::notice::check(&menu);
            ui.invoke_intro_start();
        }
    });
    let weak = menu.as_weak();
    // The mouse button that is down as Back.
    let back = Cell::new(None);
    menu.window().on_winit_window_event(move |_, event| {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        use slint::winit_030::winit::event::{ElementState, TouchPhase};
        if let WindowEvent::Focused(focused) = event {
            crate::apps::focused(&menu, *focused);
        }
        if matches!(event, WindowEvent::CursorMoved { .. }) {
            crate::phone::mouse_moved(&menu);
        }
        if matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } | WindowEvent::KeyboardInput {
                event: slint::winit_030::winit::event::KeyEvent {
                    state: ElementState::Pressed,
                    ..
                },
                ..
            } | WindowEvent::MouseWheel { .. }
                | WindowEvent::Touch(slint::winit_030::winit::event::Touch {
                    phase: TouchPhase::Started,
                    ..
                })
        ) || ((!ui.get_asleep() || moved_wakes())
            && matches!(event, WindowEvent::CursorMoved { .. }))
        {
            let covered = ui.get_asleep() || ui.get_countdown() > 0;
            ui.invoke_activity();
            if covered {
                return slint::winit_030::EventResult::PreventDefault;
            }
        }
        // With a mouse alone the right button, or one on its side, is Back, also
        // held. A page in Chrome gets its own clicks.
        use slint::winit_030::winit::event::MouseButton;
        let in_chrome = ui.get_page() == Page::Browser && menu.global::<Web>().get_ready();
        if let WindowEvent::MouseInput {
            state,
            button: button @ (MouseButton::Right | MouseButton::Back),
            ..
        } = event
            && match state {
                ElementState::Pressed => !in_chrome,
                // Only the end of a press that was Back, not of one that woke the TV.
                ElementState::Released => back.get() == Some(*button),
            }
        {
            let down = *state == ElementState::Pressed;
            back.set(down.then_some(*button));
            // Not from within the event that is being handled. The event loop
            // keeps the order, which two timers due at once do not.
            let _ = menu
                .as_weak()
                .upgrade_in_event_loop(move |menu| back_button(&menu, down));
            return slint::winit_030::EventResult::PreventDefault;
        }
        slint::winit_030::EventResult::Propagate
    });
    let weak = menu.as_weak();
    let tick = Cell::new((uptime(), Instant::now()));
    ui.on_idle_tick(move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        // A wake by the TV or the phone brings no input, and the waking click
        // is often lost. The first tick after any wake clears the sleep screen
        // as input would. Nothing sleeps under WSL or in tests.
        let now = (uptime(), Instant::now());
        let sleeps = !cfg!(test) && !menu.global::<Net>().get_host();
        if resumed(tick.replace(now), now) && sleeps {
            crate::power_button::woke();
            // The system can have slept without `start`, by a key of its own.
            crate::signin::slept(&menu);
            ui.invoke_activity();
            return;
        }
        if ui.get_asleep() || ui.get_demo() {
            return;
        }
        if blocked(&menu) {
            ui.invoke_activity();
            return;
        }
        match remaining(ui.get_seconds(), last.get().elapsed().as_secs()) {
            Some(0) => start(&menu),
            n => ui.set_countdown(n.unwrap_or(0)),
        }
    });
}

/// A mouse button pressed or let go as the Back key, so holding it does what
/// holding the key does.
pub fn back_button(menu: &MenuWindow, down: bool) {
    use slint::platform::{
        Key,
        WindowEvent::{KeyPressed, KeyReleased},
    };
    let text = Key::Escape.into();
    menu.window().dispatch_event(if down {
        KeyPressed { text }
    } else {
        KeyReleased { text }
    });
}

/// How PC TV sleeps, from `PC_TV_SLEEP` in pctv.env. Standby only turns the
/// screen off, so the phone and the TV can wake it. Suspend and hibernate are
/// what systemd is asked for. They save more, but their network is off, so only
/// a key or a click wakes them. Hibernate needs swap of at least the RAM.
fn mode(value: Option<&str>) -> &'static str {
    match value {
        Some("suspend") => "suspend",
        Some("hibernate") => "hibernate",
        _ => "standby",
    }
}

/// Turns the screen "off" or "on". `session.sh` keeps X from doing it by
/// itself, and `-dpms` restores that.
fn screen(state: &'static str) {
    if cfg!(test) {
        return;
    }
    std::thread::spawn(move || {
        let _ = Command::new("xset").args(["dpms", "force", state]).status();
        if state == "on" {
            let _ = Command::new("xset").arg("-dpms").status();
        }
    });
}

/// The screen goes off a moment after the menu is covered. Until then the hand
/// is still on the mouse that chose Sleep.
fn standby(menu: &MenuWindow) {
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_secs(3), move || {
        if weak
            .upgrade()
            .is_some_and(|menu| menu.global::<Ui>().get_asleep())
        {
            *DARK.lock().unwrap() = Some(Instant::now());
            screen("off");
        }
    });
}

/// After a cable or a TV was switched, which turns the screen in use on. A TV
/// that has come back, switched on or over to this input, ends standby.
// ponytail: a TV that never drops its side of the cable gives no sign. That
// needs CEC, see #12.
pub fn replugged(menu: &MenuWindow, tv_back: bool) {
    let Some(since) = dark() else { return };
    if tv_back && since.elapsed() > SETTLE {
        menu.global::<Ui>().invoke_activity();
    } else {
        // The mode just set reports as a change of its own.
        settle();
        screen("off");
    }
}

pub fn start(menu: &MenuWindow) {
    let ui = menu.global::<Ui>();
    ui.set_countdown(0);
    ui.set_asleep(true);
    ASLEEP.store(true, Ordering::Relaxed);
    menu.global::<Net>().set_reveal(false);
    // Before the box sleeps, so that no wake shows what was open.
    crate::signin::slept(menu);
    let mode = mode(std::env::var("PC_TV_SLEEP").ok().as_deref());
    // WSL and tests keep their screen, the menu is black there.
    let covers = cfg!(test) || menu.global::<Net>().get_host();
    if !covers {
        crate::power::started(mode);
    }
    match mode {
        "standby" if covers => {}
        "standby" => standby(menu),
        verb => request(menu, verb, "sleep.failed"),
    }
}

/// Sleep, power off or restart through systemd, off the UI thread. A refusal
/// wakes the screen and shows the message `failed`.
pub fn request(menu: &MenuWindow, verb: &'static str, failed: &'static str) {
    // Never send a host power request from tests or WSL.
    if cfg!(test) || menu.global::<Ui>().get_demo() || menu.global::<Net>().get_host() {
        return;
    }
    if matches!(verb, "reboot" | "poweroff") {
        crate::updates::trial::end();
    }
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        // Tells it apart from the power key, which logind acts on by itself.
        crate::power::log(&format!("PC TV asks systemd for {verb}"));
        let ok = Command::new("systemctl")
            .args(["--no-ask-password", verb])
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            let _ = weak.upgrade_in_event_loop(move |menu| {
                menu.global::<Ui>().invoke_activity();
                let ui = menu.global::<Ui>();
                if ui.get_locked() {
                    // The sign-in screen covers the message.
                    ui.set_sign_in_note(t(failed).into());
                } else {
                    menu.set_message(t(failed).into());
                }
            });
        }
    });
}

#[test]
fn sleep_countdown_and_short_delays() {
    assert_eq!(remaining(0, 99999), None);
    assert_eq!(remaining(90, 59), None);
    assert_eq!(remaining(90, 60), Some(30));
    assert_eq!(remaining(90, 89), Some(1));
    assert_eq!(remaining(90, 91), Some(0));
    assert_eq!(remaining(5, 4), None);
    assert_eq!(remaining(5, 5), Some(0));
}

#[test]
fn resume_shows_as_uptime_running_ahead() {
    let t = Instant::now();
    let later = t + std::time::Duration::from_millis(500);
    assert!(!resumed((Some(100.0), t), (Some(100.5), later)));
    assert!(!resumed((Some(100.0), t), (Some(102.4), later)));
    assert!(resumed((Some(100.0), t), (Some(160.5), later)));
    assert!(!resumed((None, t), (Some(160.5), later)));
}

#[test]
fn sleep_is_standby_unless_another_mode_is_set() {
    assert_eq!(mode(None), "standby");
    assert_eq!(mode(Some("")), "standby");
    assert_eq!(mode(Some("poweroff")), "standby");
    assert_eq!(mode(Some("suspend")), "suspend");
    assert_eq!(mode(Some("hibernate")), "hibernate");
}

#[test]
fn a_tv_that_returns_ends_standby_but_not_right_after_the_screen_goes_off() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let after = |seconds, tv_back| {
        ui.set_asleep(true);
        *DARK.lock().unwrap() = Instant::now().checked_sub(Duration::from_secs(seconds));
        replugged(&menu, tv_back);
        ui.get_asleep()
    };
    assert!(after(60, false));
    assert!(after(2, true));
    assert!(!after(60, true));
    assert!(dark().is_none());
}

#[test]
fn sleep_overlay_preserves_page_and_blocks_during_playback() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_page(Page::Video);
    ui.set_playing(true);
    assert!(blocked(&menu));
    ui.set_playing(false);
    assert!(!blocked(&menu));
    // A copy goes on behind any page.
    menu.global::<Media>().set_busy(true);
    for page in [Page::Home, Page::Files, Page::Video] {
        ui.set_page(page);
        assert!(blocked(&menu));
    }
    menu.global::<Media>().set_busy(false);
    assert!(!blocked(&menu));
    ui.set_terminal_open(true);
    assert!(blocked(&menu));
    ui.set_terminal_open(false);
    ui.set_update_status("updates.installing".into());
    assert!(blocked(&menu));
    ui.set_update_status("updates.ready".into());
    assert!(!blocked(&menu));
    ui.set_page(Page::Browser);
    menu.global::<Web>().set_playing(true);
    assert!(blocked(&menu));
    ui.set_page(Page::Settings);
    ui.set_section(crate::Section::Power);
    ui.invoke_activate(16);
    assert!(ui.get_asleep());
    ui.invoke_activity();
    assert!(!ui.get_asleep());
    assert_eq!(ui.get_page(), Page::Settings);
}

#[test]
fn power_off_and_restart_ask_first() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_page(Page::Settings);
    ui.set_section(crate::Section::Power);
    // Power off opens on Sleep instead, Restart on Restart. Cancel goes Home.
    ui.invoke_activate(18);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 0));
    ui.invoke_activate(3);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Home, 3));
    crate::navigation::go(&ui, Page::Settings, 17);
    ui.invoke_activate(17);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));
    ui.invoke_activate(0);
    assert_eq!(ui.get_page(), Page::Home);
    assert!(ui.get_asleep());
}
