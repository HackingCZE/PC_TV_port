//! The laptop's power button. A short press turns the laptop off, unless a
//! program asks systemd-logind to leave the button alone. The menu asks for
//! that as long as it runs: a press then wakes PC TV or opens the Power
//! question. The request ends with the menu, however that ends, so a laptop
//! without a menu can still be shut down in order. A button held for seconds is
//! the firmware's and always cuts the power.
use crate::{MenuWindow, Ui, navigation};
use slint::{ComponentHandle, Weak, winit_030::WinitWindowAccessor};
use std::{
    cell::Cell,
    error::Error,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use x11rb::connection::Connection;
use x11rb::protocol::{
    Event,
    xproto::{ConnectionExt as _, GrabMode, ModMask},
};

/// KEY_POWER is 116 in the kernel, and X adds 8 to every code whatever the
/// keyboard layout. For X the button is one more keyboard.
const BUTTON: u8 = 116 + 8;

/// A press can arrive twice, from two devices of the laptop, or late, after the
/// laptop has woken from suspend by it. So a wake or a press that counted
/// makes the presses after it not count for this long.
const SAME: Duration = Duration::from_secs(3);

/// A menu that has not answered by then hangs. A weak laptop that starts
/// Chrome or runs out of memory can be slow for a while, and a second press
/// must not turn it off then.
const ANSWER: Duration = Duration::from_secs(20);

/// How often the lock is looked at. Each loss doubles this up to the second
/// number, so a system that refuses it is not asked for ever.
const CHECK: (Duration, Duration) = (Duration::from_secs(10), Duration::from_secs(600));

thread_local! {
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Input woke PC TV or stopped the countdown to sleep.
pub fn woke() {
    LAST.set(Some(Instant::now()));
}

pub fn press(menu: &MenuWindow) {
    let ui = menu.global::<Ui>();
    let covered = ui.get_asleep() || ui.get_countdown() > 0;
    let same = LAST.get().is_some_and(|at| at.elapsed() < SAME);
    // This calls `woke` when PC TV is covered.
    ui.invoke_activity();
    // As any key, it does nothing during the logo video or while an update
    // installs, which must not be cut short.
    if covered || same || ui.get_intro() || ui.get_updating() {
        return;
    }
    LAST.set(Some(Instant::now()));
    // The terminal or an app may cover the menu.
    menu.window()
        .with_winit_window(|window| window.focus_window());
    crate::apps::behind(menu);
    if ui.get_locked() {
        crate::signin::ask_power(menu);
    } else {
        navigation::power_question(menu);
    }
}

/// Keeps logind from acting on the button while it lives. `cat` ends when its
/// input closes, which also happens when the menu crashes or is killed.
struct Lock(Child);

impl Lock {
    fn take() -> std::io::Result<Self> {
        Command::new("systemd-inhibit")
            .args(["--what=handle-power-key", "--mode=block", "--who=PC TV"])
            .args(["--why=The button wakes PC TV or opens its Power question"])
            .args(["--no-ask-password", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map(Self)
    }

    /// The system refused it, as it may before the session is ready, or its
    /// process was killed. Then logind turns the laptop off on every press.
    fn lost(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // This closes the input first.
        let _ = self.0.wait();
    }
}

/// Follows the button in the TV session.
pub fn watch(menu: &MenuWindow) {
    let weak = menu.as_weak();
    thread::spawn(move || {
        if let Err(error) = follow(&weak) {
            eprintln!("PC TV leaves the power button to the system: {error}");
        }
    });
}

fn follow(menu: &Weak<MenuWindow>) -> Result<(), Box<dyn Error>> {
    let (x, screen) = x11rb::connect(None)?;
    let root = x.setup().roots[screen].root;
    // Straight from X, so that it arrives whichever window has the focus, and
    // only here.
    x.grab_key(
        true,
        root,
        ModMask::ANY,
        BUTTON,
        GrabMode::ASYNC,
        GrabMode::ASYNC,
    )?
    .check()?;
    let (tx, presses) = mpsc::channel();
    thread::spawn(move || {
        while let Ok(event) = x.wait_for_event() {
            // While the button is down, the grab brings every other key too.
            if matches!(event, Event::KeyPress(key) if key.detail == BUTTON) && tx.send(()).is_err()
            {
                break;
            }
        }
    });
    let mut check = CHECK.0;
    loop {
        let mut lock = Lock::take()?;
        let answer = loop {
            match presses.recv_timeout(check) {
                Ok(()) => {}
                Err(mpsc::RecvTimeoutError::Timeout) if lock.lost() => break None,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(error) => return Err(error.into()),
            }
            let (tx, rx) = mpsc::channel();
            menu.upgrade_in_event_loop(move |menu| {
                let _ = tx.send(());
                press(&menu);
            })?;
            if rx.recv_timeout(ANSWER).is_err() {
                break Some(rx);
            }
        };
        drop(lock);
        if let Some(answer) = answer {
            // The next press shuts the laptop down, unless the menu comes back.
            eprintln!("PC TV hangs and leaves the power button to the system");
            answer.recv()?;
        } else {
            eprintln!("PC TV lost its hold on the power button and takes it again");
            check = (check * 2).min(CHECK.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Media, Net, Page, Section, Web, entry};
    use slint::{Model, platform::Key};

    fn later() {
        LAST.set(None);
    }

    fn menu() -> MenuWindow {
        i_slint_backend_testing::init_no_event_loop();
        later();
        crate::dashboard(false).unwrap()
    }

    #[test]
    fn a_lock_that_ended_is_noticed_and_one_let_go_leaves_no_process() {
        let run = |program: &str| {
            let mut command = Command::new(program);
            Lock(command.stdin(Stdio::piped()).spawn().unwrap())
        };
        let mut refused = run("false");
        while !refused.lost() {
            thread::sleep(Duration::from_millis(10));
        }
        let mut held = run("cat");
        assert!(!held.lost());
        let process = format!("/proc/{}", held.0.id());
        drop(held);
        assert!(!std::path::Path::new(&process).exists());
    }

    #[test]
    fn one_press_wakes_and_the_next_one_asks() {
        let menu = menu();
        let ui = menu.global::<Ui>();
        navigation::go(&ui, Page::Settings, 10);
        ui.set_asleep(true);
        press(&menu);
        assert!(!ui.get_asleep());
        // The same press from a second device, or the key that woke it.
        press(&menu);
        assert_eq!(ui.get_page(), Page::Settings);
        later();
        press(&menu);
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 0));
        // More presses neither answer the question nor move its focus.
        ui.set_focus_id(3);
        for _ in 0..3 {
            later();
            press(&menu);
        }
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 3));
        ui.invoke_activate(3);
        assert_eq!(ui.get_page(), Page::Home);
    }

    #[test]
    fn a_press_after_another_wake_or_in_the_countdown_does_not_ask() {
        let menu = menu();
        let ui = menu.global::<Ui>();
        ui.set_asleep(true);
        ui.invoke_activity();
        press(&menu);
        assert_eq!(ui.get_page(), Page::Home);
        later();
        ui.set_countdown(9);
        press(&menu);
        assert_eq!((ui.get_page(), ui.get_countdown()), (Page::Home, 0));
        later();
        ui.set_intro(true);
        press(&menu);
        assert_eq!(ui.get_page(), Page::Home);
    }

    #[test]
    fn the_question_leaves_every_page_as_home_does() {
        let menu = menu();
        let ui = menu.global::<Ui>();
        let web = menu.global::<Web>();
        // Chrome that shows a page is paused, not closed.
        navigation::go(&ui, Page::Browser, 0);
        web.set_ready(true);
        press(&menu);
        assert_eq!(ui.get_page(), Page::Power);
        assert!(ui.get_chrome_paused());
        // The list of a Wi-Fi network's security does not stay open.
        navigation::go(&ui, Page::Connection, 48);
        menu.global::<Net>().set_choosing(true);
        later();
        press(&menu);
        assert_eq!(ui.get_page(), Page::Power);
        assert!(!menu.global::<Net>().get_choosing());
        // A site being placed is given up.
        navigation::go(&ui, Page::Home, 7);
        ui.set_moving(0);
        later();
        press(&menu);
        assert_eq!((ui.get_page(), ui.get_moving()), (Page::Power, -1));
    }

    #[test]
    fn what_is_open_stays_open_and_a_notice_unanswered() {
        let menu = menu();
        let ui = menu.global::<Ui>();
        let media = menu.global::<Media>();
        let open = || ui.get_active().iter().collect::<Vec<_>>();
        // A video on the screen, also after Sleep instead.
        menu.invoke_launch(1);
        navigation::go(&ui, Page::Video, 0);
        press(&menu);
        assert_eq!((ui.get_page(), open()), (Page::Power, vec![1]));
        ui.invoke_activate(0);
        assert!(ui.get_asleep());
        assert_eq!(open(), [1]);
        press(&menu);
        assert_eq!((ui.get_asleep(), ui.get_page()), (false, Page::Home));
        // Files under a question about an update and with a copy running. The
        // Power page warns about the copy by `Media.task`.
        menu.invoke_launch(3);
        media.set_task("Copying 10 %".into());
        ui.set_update_status("updates.new".into());
        ui.set_update_waiting(true);
        assert!(ui.get_update_notice());
        later();
        press(&menu);
        assert_eq!((ui.get_page(), open()), (Page::Power, vec![1, 3]));
        assert!(ui.get_update_waiting() && !ui.get_update_notice());
        ui.invoke_activate(3);
        assert!(ui.get_update_notice() && !media.get_task().is_empty());
    }

    #[test]
    fn an_update_that_installs_is_not_cut_short() {
        let menu = menu();
        let ui = menu.global::<Ui>();
        navigation::go(&ui, Page::Settings, 10);
        // The updates of PC TV and those of Debian.
        for (pc_tv, debian) in [("updates.installing", ""), ("", "debian.installing")] {
            ui.set_update_status(pc_tv.into());
            ui.set_debian_status(debian.into());
            ui.set_locked(false);
            later();
            press(&menu);
            assert_eq!(ui.get_page(), Page::Settings);
            ui.set_locked(true);
            press(&menu);
            assert!(!ui.get_locked_power());
            // It still wakes.
            ui.set_asleep(true);
            press(&menu);
            assert!(!ui.get_asleep());
        }
    }

    #[test]
    fn the_question_comes_over_an_app_and_in_standby_the_button_only_wakes() {
        let menu = menu();
        menu.show().unwrap();
        let ui = menu.global::<Ui>();
        navigation::go(&ui, Page::Apps, 0);
        crate::apps::tests::waiting(&menu, "A");
        ui.set_asleep(true);
        press(&menu);
        assert_eq!((ui.get_asleep(), ui.get_page()), (false, Page::Apps));
        assert!(ui.get_app_front());
        later();
        press(&menu);
        // The app goes on behind the question, which the phone can answer.
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 0));
        assert_eq!((ui.get_app_front(), ui.get_extra_running()), (false, 1));
        crate::remote::input(&menu, "/key/right", "");
        assert_eq!(ui.get_focus_id(), 1);
        // One that takes a while to close still covers the sign-in screen.
        ui.set_sign_in(2);
        crate::sleep::start(&menu);
        press(&menu);
        crate::apps::focused(&menu, false);
        assert!(ui.get_locked() && ui.get_app_front());
        later();
        press(&menu);
        assert!(ui.get_locked_power() && !ui.get_app_front());
        menu.invoke_launch(4);
        assert!(ui.get_locked_power() && !ui.get_app_front());
        menu.hide().unwrap();
    }

    #[test]
    fn the_sign_in_screen_wakes_first_and_then_asks_only_how_to_turn_off() {
        let menu = menu();
        let ui = menu.global::<Ui>();
        let typed = || ui.get_masks().row_data(0).unwrap();
        ui.set_sign_in(2);
        crate::sleep::start(&menu);
        for _ in 0..2 {
            press(&menu);
            assert!(!ui.get_asleep() && ui.get_locked() && !ui.get_locked_power());
        }
        ui.invoke_key("q".into());
        let ask = || {
            later();
            press(&menu);
            assert_eq!((ui.get_locked_power(), ui.get_focus_id()), (true, 2));
        };
        ask();
        // Neither typing, the screen underneath, an app nor a phone gets in.
        ui.invoke_key("w".into());
        for id in [entry::FIELD, entry::KEYS, entry::LAST + 1, 3, -1] {
            ui.invoke_activate(id);
        }
        menu.invoke_launch(3);
        crate::remote::input(&menu, "/key/ok", "");
        assert!(ui.get_locked_power() && !ui.get_sign_in_busy());
        assert_eq!(typed(), "•");
        // Arrows stay on its buttons.
        for (key, focus) in [(Key::UpArrow, 2), (Key::LeftArrow, 1), (Key::LeftArrow, 0)] {
            ui.invoke_key(key.into());
            assert_eq!(ui.get_focus_id(), focus);
        }
        ui.invoke_key(Key::Escape.into());
        // Cancel in every way, and both answers: tests turn nothing off.
        let back = || {
            assert!(ui.get_locked() && !ui.get_locked_power());
            assert_eq!(
                (ui.get_page(), ui.get_focus_id()),
                (Page::Home, entry::FIELD)
            );
            assert_eq!(typed(), "•");
        };
        back();
        for key in [Key::Backspace, Key::Home, Key::Return] {
            ask();
            ui.invoke_key(key.into());
            back();
        }
        for id in 0..3 {
            ask();
            ui.invoke_activate(id);
            back();
        }
        // Sleep takes it away with what was typed.
        ask();
        crate::sleep::start(&menu);
        assert!(ui.get_locked() && !ui.get_locked_power());
        assert_eq!((ui.get_focus_id(), typed().as_str()), (entry::FIELD, ""));
    }

    #[test]
    fn the_wizard_comes_back_after_the_question() {
        let menu = menu();
        let ui = menu.global::<Ui>();
        let back: slint::SharedString = slint::platform::Key::Escape.into();
        navigation::go(&ui, Page::Setup, 4);
        press(&menu);
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 0));
        ui.invoke_key(back.clone());
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Setup, 4));
        later();
        press(&menu);
        ui.invoke_activate(3);
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Setup, 4));
        // From elsewhere it leads Home.
        navigation::go(&ui, Page::Settings, 10);
        later();
        press(&menu);
        ui.invoke_key(back.clone());
        assert_eq!(ui.get_page(), Page::Home);
        // A wizard left from the phone while it asked is not gone back to.
        navigation::go(&ui, Page::Setup, 4);
        later();
        press(&menu);
        ui.set_section(Section::Power);
        navigation::go(&ui, Page::Settings, 18);
        ui.invoke_activate(18);
        assert_eq!(ui.get_page(), Page::Power);
        ui.invoke_key(back);
        assert_eq!(ui.get_page(), Page::Home);
    }
}
