use crate::{MenuWindow, Net, Page, Ui, Web, t};
use slint::{
    ComponentHandle,
    winit_030::{WinitWindowAccessor, winit::event::WindowEvent},
};
use std::{cell::Cell, rc::Rc, time::Instant};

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
    if ui.get_terminal_open() || ui.get_extra_running() > 0 || ui.get_ssh_busy() {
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
        if woke {
            ui.invoke_intro_start();
        }
    });
    let weak = menu.as_weak();
    menu.window().on_winit_window_event(move |_, event| {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        use slint::winit_030::winit::event::{ElementState, TouchPhase};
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
        ) || (!ui.get_asleep() && matches!(event, WindowEvent::CursorMoved { .. }))
        {
            let covered = ui.get_asleep() || ui.get_countdown() > 0;
            ui.invoke_activity();
            if covered {
                return slint::winit_030::EventResult::PreventDefault;
            }
        }
        // With a mouse alone the right button, or one on its side, goes back.
        // A page in Chrome gets its own clicks.
        use slint::winit_030::winit::event::MouseButton;
        let in_chrome = ui.get_page() == Page::Browser && menu.global::<Web>().get_ready();
        if let WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Right | MouseButton::Back,
            ..
        } = event
            && !in_chrome
        {
            let weak = menu.as_weak();
            // Not from within the event that is being handled.
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                let Some(menu) = weak.upgrade() else { return };
                let text: slint::SharedString = slint::platform::Key::Escape.into();
                use slint::platform::WindowEvent::{KeyPressed, KeyReleased};
                menu.window()
                    .dispatch_event(KeyPressed { text: text.clone() });
                menu.window().dispatch_event(KeyReleased { text });
            });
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

/// What sleep asks systemd for, from `PC_TV_SLEEP` in pctv.env. Suspend wakes
/// in seconds on a click or key. Hibernate keeps the session through a power
/// cut, but needs swap of at least the RAM and seldom wakes on USB input.
fn mode(value: Option<&str>) -> &'static str {
    if value == Some("hibernate") {
        "hibernate"
    } else {
        "suspend"
    }
}

pub fn start(menu: &MenuWindow) {
    let ui = menu.global::<Ui>();
    ui.set_countdown(0);
    ui.set_asleep(true);
    menu.global::<Net>().set_reveal(false);
    let verb = mode(std::env::var("PC_TV_SLEEP").ok().as_deref());
    request(menu, verb, "sleep.failed");
}

/// Sleep, power off or restart through systemd, off the UI thread. A refusal
/// wakes the screen and shows the message `failed`.
pub fn request(menu: &MenuWindow, verb: &'static str, failed: &'static str) {
    // Never send a host power request from tests or WSL.
    if cfg!(test) || menu.global::<Ui>().get_demo() || menu.global::<Net>().get_host() {
        return;
    }
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        let ok = std::process::Command::new("systemctl")
            .args(["--no-ask-password", verb])
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            let _ = weak.upgrade_in_event_loop(move |menu| {
                menu.global::<Ui>().invoke_activity();
                menu.set_message(t(failed).into());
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
fn sleep_mode_is_suspend_unless_hibernate_is_set() {
    assert_eq!(mode(None), "suspend");
    assert_eq!(mode(Some("")), "suspend");
    assert_eq!(mode(Some("poweroff")), "suspend");
    assert_eq!(mode(Some("hibernate")), "hibernate");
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
    ui.set_terminal_open(true);
    assert!(blocked(&menu));
    ui.set_terminal_open(false);
    ui.set_page(Page::Browser);
    menu.global::<Web>().set_playing(true);
    assert!(blocked(&menu));
    ui.set_page(Page::Settings);
    ui.set_section(8);
    ui.invoke_activate(10);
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
    ui.set_section(8);
    // Power off opens on Sleep instead, Restart on Restart. Cancel goes Home.
    ui.invoke_activate(12);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 0));
    ui.invoke_activate(3);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Home, 3));
    crate::navigation::go(&ui, Page::Settings, 11);
    ui.invoke_activate(11);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));
    ui.invoke_activate(0);
    assert_eq!(ui.get_page(), Page::Home);
    assert!(ui.get_asleep());
}
