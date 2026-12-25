use super::*;
use slint::{
    LogicalPosition, LogicalSize,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::cell::Cell;

mod settings;

fn press(menu: &MenuWindow, key: Key) {
    menu.window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    menu.window()
        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

// PC_TV_TEST_SIZE=1920x1080 measures a larger window than the default.
fn resize(menu: &MenuWindow) {
    let size = std::env::var("PC_TV_TEST_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some(slint::PhysicalSize::new(w.parse().ok()?, h.parse().ok()?))
    });
    if let Some(size) = size {
        menu.window().set_size(size);
    }
}

#[test]
#[ignore = "Measure WSLg frame intervals during local playback, needs PC_TV_MEDIA_ROOT"]
fn measure_video_playback() {
    let menu = dashboard(false).unwrap();
    resize(&menu);
    menu.show().unwrap();
    menu.invoke_launch(1);
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let samples = RefCell::new(Vec::new());
    let last = Cell::new(std::time::Instant::now());
    // When the measured part began and the frames libmpv had dropped by then.
    let from = Cell::new(None);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let menu = weak.unwrap();
            let ui = menu.global::<Ui>();
            let media = menu.global::<Media>();
            let now = std::time::Instant::now();
            let interval = now.duration_since(last.replace(now)).as_millis();
            if ui.get_page() != Page::Video {
                if media.get_count() > 0 {
                    ui.invoke_activate(20);
                }
                return;
            }
            if !media.get_ready() {
                return;
            }
            let (rate, dropped) = *crate::media::STATS.lock().unwrap();
            let (since, lost) = from.get().unwrap_or((now, dropped));
            // Skip the first two seconds, where the player still catches up.
            if now.duration_since(since) < Duration::from_secs(2) {
                from.set(Some((since, dropped)));
                return;
            }
            let mut intervals = samples.borrow_mut();
            intervals.push(interval);
            if now.duration_since(since) >= Duration::from_secs(12) {
                intervals.sort_unstable();
                println!(
                    "10 s of playback at {:?}: UI tick median {} ms, p95 {} ms, \
                     {:.0} of {:.0} frames dropped",
                    menu.window().size(),
                    intervals[intervals.len() / 2],
                    intervals[intervals.len() * 95 / 100],
                    dropped - lost,
                    rate * 10.
                );
                slint::quit_event_loop().unwrap();
            }
        },
    );
    slint::run_event_loop().unwrap();
}

#[test]
#[ignore = "Measure WSLg frame delivery for a full-page animation in Chrome"]
fn measure_chrome_playback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("motion.html");
    std::fs::write(
        &path,
        r#"<!doctype html><style>*{margin:0}canvas{width:100vw;height:100vh;display:block}</style>
        <canvas width=640 height=360></canvas><script>
        const ctx = document.querySelector('canvas').getContext('2d');
        let n = 0;
        (function draw() {
            ctx.fillStyle = `hsl(${n % 360} 60% 40%)`; ctx.fillRect(0, 0, 640, 360);
            ctx.fillStyle = 'white'; ctx.fillRect(n++ * 7 % 600, 160, 40, 40);
            requestAnimationFrame(draw);
        })();
        onkeydown = e => { if (e.key === 'f') document.documentElement.requestFullscreen(); };
        </script>"#,
    )
    .unwrap();
    // PC_TV_TEST_PAGE measures another page, such as a video. It has to go
    // fullscreen on the F key like the page above.
    let page = std::env::var("PC_TV_TEST_PAGE").ok();
    // A video needs longer than the animation to load and to start.
    let mut settle = Duration::from_secs(if page.is_some() { 20 } else { 2 });
    let (menu, browser) = build_dashboard(false).unwrap();
    // The optional clock keeps fullscreen frames on the Slint path.
    let clock = std::env::var_os("PC_TV_TEST_CLOCK").is_some();
    menu.global::<Ui>().set_chrome_clock(clock);
    resize(&menu);
    menu.show().unwrap();
    browser.open_profile(
        &menu,
        &page.unwrap_or_else(|| format!("file://{}", path.display())),
        dir.path().join("profile"),
    );
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let mut ready = None;
    let mut last = std::time::Instant::now();
    let mut shown = slint::Image::default();
    let mut intervals = Vec::new();
    let mut frames = 0;
    // Frames per second from the readout, one entry per change. Fullscreen
    // frames bypass Slint, and with PC_TV_FPS=1 only the readout counts them.
    let mut readout: Vec<String> = Vec::new();
    let mut fullscreen = false;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            let now = std::time::Instant::now();
            let interval = now
                .duration_since(std::mem::replace(&mut last, now))
                .as_millis();
            if !web.get_ready() {
                return;
            }
            // Let the page and each window mode settle before sampling.
            let since = *ready.get_or_insert(now);
            if now.duration_since(since) < settle {
                return;
            }
            intervals.push(interval);
            let frame = web.get_frame();
            frames += usize::from(frame != shown);
            shown = frame;
            let reading = super::FRAME_READING.lock().unwrap().0.clone();
            let reading = reading.split(' ').next().unwrap_or_default();
            if readout.last().map(String::as_str) != Some(reading) {
                readout.push(reading.into());
            }
            // Ten seconds of playback.
            if now.duration_since(since) < settle + Duration::from_secs(10) {
                return;
            }
            let seconds = intervals.iter().sum::<u128>() as f32 / 1000.;
            intervals.sort_unstable();
            println!(
                "Chrome {} at {:?}: UI tick median {} ms, p95 {} ms, {:.0} Slint frames per second, readout {:?}",
                if fullscreen { "fullscreen" } else { "windowed" },
                menu.window().size(),
                intervals[intervals.len() / 2],
                intervals[intervals.len() * 95 / 100],
                frames as f32 / seconds,
                readout
            );
            if fullscreen {
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            fullscreen = true;
            // The page is already running.
            settle = Duration::from_secs(3);
            ready = None;
            intervals.clear();
            readout.clear();
            frames = 0;
            web.invoke_key("f".into(), false, false, false);
        },
    );
    slint::run_event_loop().unwrap();
}

#[test]
#[ignore = "Measure full-window render time per appearance option, needs a graphical session"]
fn measure_render() {
    let menu = dashboard(true).unwrap();
    resize(&menu);
    menu.show().unwrap();
    let weak = menu.as_weak();
    // Let the window reach its final size before drawing.
    slint::Timer::single_shot(Duration::from_millis(500), move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        println!("Full redraw at {:?}", menu.window().size());
        for page in ["Home", "Settings"] {
            for (name, performance, wallpaper) in [
                ("default", false, 0),
                ("no wallpaper, rounded", false, 3),
                ("no wallpaper, square", true, 3),
                ("performance mode", true, 0),
            ] {
                ui.set_wallpaper(wallpaper);
                ui.set_performance(performance);
                if performance && wallpaper == 0 {
                    snapshot(&menu, &format!("performance-{page}"));
                }
                menu.window().take_snapshot().unwrap();
                let start = std::time::Instant::now();
                for _ in 0..20 {
                    menu.window().take_snapshot().unwrap();
                }
                println!(
                    "{page}, {name}: {:.1} ms",
                    start.elapsed().as_secs_f32() * 50.
                );
            }
            ui.set_performance(false);
            ui.invoke_activate(1);
            ui.invoke_activate(2);
        }
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
}

#[test]
#[ignore = "Measure WSLg frame intervals while moving between home tiles"]
fn measure_pointer_response() {
    let menu = dashboard(true).unwrap();
    resize(&menu);
    menu.show().unwrap();
    let scale = menu.window().size().width as f32 / 1280.;
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let samples = RefCell::new(Vec::new());
    let last = Cell::new(std::time::Instant::now());
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let menu = weak.unwrap();
            let mut intervals = samples.borrow_mut();
            let now = std::time::Instant::now();
            intervals.push(now.duration_since(last.replace(now)).as_millis());
            let n = intervals.len();
            if n >= 45 {
                let measured = &mut intervals[5..];
                measured.sort_unstable();
                println!(
                    "40 UI ticks during pointer input, median {} ms, p95 {} ms",
                    measured[20], measured[37]
                );
                slint::quit_event_loop().unwrap();
                return;
            }
            menu.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(
                    (200. + (n / 5 % 4) as f32 * 293.) * scale,
                    250. * scale,
                ),
            });
        },
    );
    slint::run_event_loop().unwrap();
}

#[test]
fn video_row_navigates_without_seeking_and_up_selects_timeline() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.window().set_size(LogicalSize::new(960., 540.));
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let media = menu.global::<Media>();
    ui.invoke_activate(4);
    assert_eq!(ui.get_page(), Page::Video);
    let pos = media.get_progress();
    for i in 1..=6 {
        press(&menu, Key::RightArrow);
        assert_eq!(ui.get_focus_id(), i);
        assert_eq!(media.get_progress(), pos);
    }
    press(&menu, Key::LeftArrow);
    press(&menu, Key::UpArrow);
    assert_eq!(ui.get_focus_id(), media.get_timeline_id());
    press(&menu, Key::RightArrow);
    assert!(media.get_progress() > pos);
    press(&menu, Key::DownArrow);
    assert_eq!(ui.get_focus_id(), 5);
    let button = PointerEventButton::Left;
    menu.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(240., 423.),
        button,
    });
    assert!(media.get_dragging());
    let position = LogicalPosition::new(696., 423.);
    menu.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    menu.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    assert!(!media.get_dragging());
    assert!((media.get_progress() - 0.75).abs() < 0.01);
    menu.hide().unwrap();
}

#[test]
fn keyboard_and_click() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let selected = Rc::new(Cell::new(None));
    let observed = selected.clone();
    menu.on_launch(move |index| observed.set(Some(index)));
    menu.window().set_size(LogicalSize::new(960., 540.));
    menu.show().unwrap();
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!(selected.get(), Some(1));
    press(&menu, Key::DownArrow);
    assert_eq!(ui.get_focus_id(), 9);
    press(&menu, Key::UpArrow);
    assert_eq!(ui.get_focus_id(), 4);
    let position = LogicalPosition::new(120., 200.);
    let button = PointerEventButton::Left;
    menu.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    menu.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(selected.get(), Some(0));
    menu.hide().unwrap();
}

#[test]
fn media_tiles_use_the_same_window_without_an_external_service() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    for (tile, place) in [(4, 0), (5, 1), (6, 4)] {
        ui.invoke_activate(tile);
        assert_eq!(ui.get_page(), Page::Files);
        assert_eq!(menu.global::<Media>().get_place(), place);
        assert!(!menu.get_launching());
        press(&menu, Key::Home);
        assert_eq!(ui.get_focus_id(), tile);
    }
    menu.hide().unwrap();
}

#[test]
fn language_switch_updates_existing_ui_and_navigation() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    assert_eq!(ui.get_apps().row_data(2).unwrap(), "Fotky");
    ui.invoke_activate(1);
    ui.invoke_activate(navigation::row(&ui, Section::Language));
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!(ui.get_language(), 1);
    assert_eq!(ui.get_apps().row_data(2).unwrap(), "Photos");
    let shown = ui.get_sections().row_data(ui.get_section_index() as usize);
    assert_eq!(shown.unwrap().title, "Language");
    assert_eq!(t("no"), "No");
    assert!(MemoryView::from_sample(None).details.starts_with("Waiting"));
    for _ in 0..ui.get_languages().row_count().div_ceil(3) {
        press(&menu, Key::DownArrow);
    }
    assert_eq!(
        ui.get_focus_id(),
        11 + ui.get_languages().row_count() as i32
    );
    ui.invoke_activate(10);
    assert_eq!(ui.get_apps().row_data(2).unwrap(), "Fotky");
    assert_eq!(t("no"), "Ne");
}

#[test]
fn setup_wizard_walks_six_steps_to_home() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    // The preview never shows the wizard by itself, and it saves nothing.
    assert!(!setup::pending(&ui) && !ui.get_setup_done());
    setup::start(&menu);
    assert_eq!(
        (ui.get_page(), ui.get_focus_id(), t("no")),
        (Page::Setup, 0, "No")
    );
    press(&menu, Key::DownArrow);
    // Moving over a language changes nothing. OK confirms it and moves to
    // Continue, and Up from there returns to the language in use.
    assert_eq!((ui.get_focus_id(), t("no")), (1, "No"));
    press(&menu, Key::Return);
    assert_eq!((ui.get_focus_id(), t("no")), (4, "Ne"));
    for key in [Key::UpArrow, Key::UpArrow] {
        press(&menu, key);
    }
    assert_eq!((ui.get_focus_id(), t("no")), (0, "Ne"));
    // Back returns a step.
    for key in [Key::Return, Key::Return, Key::Escape] {
        press(&menu, key);
    }
    assert_eq!(t("no"), "No");
    // The time zone, 5, comes after the language.
    for step in [0, 5, 1, 2, 3, 4] {
        assert_eq!(
            (ui.get_page(), ui.get_setup_step(), ui.get_focus_id()),
            (Page::Setup, step, 4)
        );
        if step == 2 {
            // The Chrome step says what it found, and a failed download
            // offers its button again. The preview downloads nothing.
            assert!(ui.get_setup_chrome() > 0);
            assert!(setup::installed(&ui, false));
            for key in [Key::UpArrow, Key::Return] {
                press(&menu, key);
            }
            assert_eq!((ui.get_focus_id(), ui.get_setup_chrome()), (5, 4));
            press(&menu, Key::DownArrow);
            // Continue waits while a download runs.
            ui.set_setup_chrome(3);
            press(&menu, Key::Return);
            assert_eq!((ui.get_setup_step(), ui.get_focus_id()), (2, 4));
            ui.set_setup_chrome(4);
        }
        if step == 3 {
            // The choice comes first, and Continue keeps the default password.
            assert_eq!(ui.get_setup_view(), 0);
            assert!(ui.get_setup_default().ends_with(": pctv"));
            for key in [Key::Return, Key::Escape] {
                press(&menu, key);
            }
            // Up lands on an own password, which shows the fields with the
            // first one focused.
            for key in [Key::UpArrow, Key::Return] {
                press(&menu, key);
            }
            assert_eq!(
                (ui.get_setup_step(), ui.get_setup_view(), ui.get_focus_id()),
                (3, 3, 10)
            );
            // Typed on the keyboard, Backspace deleting instead of going
            // back and Tab moving to the second field. Right and down to
            // Space at the end of the keys, which types into that field. The
            // fields show bullets.
            for text in ["a", "b"] {
                menu.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
            }
            for key in [Key::Backspace, Key::Tab, Key::RightArrow] {
                press(&menu, key);
            }
            for _ in 0..4 {
                press(&menu, Key::DownArrow);
            }
            press(&menu, Key::Return);
            let masks: Vec<String> = ui.get_masks().iter().map(String::from).collect();
            assert_eq!(
                (ui.get_focus_id(), masks),
                (56, vec!["•".into(), "•".into(), String::new()])
            );
            // The capitals key, two above Space.
            ui.invoke_activate(34);
            assert_eq!(ui.get_letters().row_data(10).unwrap(), "Q");
            // Continue sets the password, or says what is wrong, empties the
            // fields and focuses the first one. The preview runs no passwd.
            let set = |expected: &str| {
                ui.invoke_activate(4);
                assert_eq!(
                    (ui.get_setup_password(), ui.get_setup_note()),
                    (3, expected.into())
                );
                assert!(ui.get_masks().iter().all(|mask| mask.is_empty()));
                assert_eq!((ui.get_focus_id(), ui.get_field()), (10, 10));
            };
            set(t("password.mismatch"));
            for text in ["x", "\t", "x"] {
                menu.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
            }
            set(t("password.none"));
            // Back returns to the choice, not to the previous step.
            press(&menu, Key::Escape);
            assert_eq!((ui.get_setup_view(), ui.get_setup_password()), (0, 0));
        }
        if step == 4 {
            // The default sites are marked. OK on no sites empties the home
            // screen and moves to Continue, and Up returns to the mark.
            for key in [Key::UpArrow, Key::DownArrow, Key::Return] {
                press(&menu, key);
            }
            assert_eq!((ui.get_sites().row_count(), ui.get_focus_id()), (0, 4));
            press(&menu, Key::UpArrow);
            assert_eq!(ui.get_focus_id(), 7);
            for key in [Key::UpArrow, Key::Return] {
                press(&menu, key);
            }
            assert_eq!((ui.get_sites().row_count(), ui.get_focus_id()), (4, 4));
        }
        press(&menu, Key::Return);
    }
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Home, 3));
    // Nothing typed stays behind.
    assert!(ui.get_masks().iter().all(|mask| mask.is_empty()));
    assert!(ui.get_setup_done());
}

#[test]
fn setup_network_step_chooses_wifi_on_the_step() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    setup::start(&menu);
    // Continue on Language and on Time zone.
    for _ in 0..2 {
        setup::activate(&menu, 4);
    }
    let wifi = connectivity::Link {
        wifi: Some(true),
        ..Default::default()
    };
    setup::show_network(&menu, &wifi);
    assert_eq!((ui.get_setup_wifi(), ui.get_focus_id()), (3, 4));
    // The Wi-Fi button lists the networks on the step itself. The preview
    // lists those of its Settings page without scanning, the first focused.
    for key in [Key::UpArrow, Key::Return] {
        press(&menu, key);
    }
    assert_eq!(
        (ui.get_page(), ui.get_setup_view(), ui.get_focus_id()),
        (Page::Setup, 2, 60)
    );
    assert_eq!(ui.get_setup_networks().row_count(), 3);
    // Back returns to the overview, not to the previous step.
    press(&menu, Key::Escape);
    assert_eq!(
        (ui.get_setup_step(), ui.get_setup_view(), ui.get_focus_id()),
        (1, 0, 5)
    );
    // An adapter pulled out while the list is open returns to the overview,
    // which says so until the adapter is back.
    press(&menu, Key::Return);
    setup::show_network(&menu, &connectivity::Link::default());
    assert_eq!(
        (ui.get_setup_view(), ui.get_setup_note(), ui.get_focus_id()),
        (0, t("setup.wifi.adapter").into(), 4)
    );
    setup::show_network(&menu, &wifi);
    assert_eq!(ui.get_setup_note(), "");
    // A secured network asks for its password in one field. Back returns to
    // the list with the field emptied, then to the overview.
    for key in [Key::UpArrow, Key::Return, Key::DownArrow, Key::Return] {
        press(&menu, key);
    }
    assert_eq!(
        (ui.get_setup_view(), ui.get_focus_id(), ui.get_setup_network()),
        (3, 10, t("demo.wifi").into())
    );
    menu.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "a".into() });
    assert_eq!(ui.get_masks().row_data(0).unwrap(), "•");
    press(&menu, Key::Escape);
    assert_eq!((ui.get_setup_view(), ui.get_focus_id()), (2, 61));
    assert!(ui.get_masks().iter().all(|mask| mask.is_empty()));
    press(&menu, Key::Escape);
    assert_eq!((ui.get_setup_step(), ui.get_setup_view()), (1, 0));
    // Getting connected moves to Continue once, and names the network.
    let home = connectivity::Link {
        network: Some("Home".into()),
        internet: true,
        ..wifi
    };
    setup::show_network(&menu, &home);
    assert_eq!(
        (ui.get_focus_id(), ui.get_setup_wifi_text()),
        (4, "Connected to Home.".into())
    );
    press(&menu, Key::LeftArrow);
    setup::show_network(&menu, &home);
    assert_eq!(ui.get_focus_id(), 3);
    // Connected by cable, a Wi-Fi adapter still offers its button.
    let cable = connectivity::Link {
        port: true,
        wired: true,
        wifi: Some(true),
        ..Default::default()
    };
    setup::show_network(&menu, &cable);
    press(&menu, Key::UpArrow);
    assert_eq!((ui.get_setup_cable(), ui.get_focus_id()), (1, 5));
    // The preview connects without nmcli once the password is typed, and the
    // overview names the network.
    for key in [Key::Return, Key::DownArrow, Key::Return] {
        press(&menu, key);
    }
    menu.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "x".into() });
    for key in [Key::RightArrow, Key::Return] {
        press(&menu, key);
    }
    assert_eq!(
        (ui.get_setup_view(), ui.get_setup_wifi_text(), ui.get_focus_id()),
        (0, "Connected to Home 5 GHz.".into(), 4)
    );
}

#[test]
fn about_page_opens_from_updates_and_back_returns_there() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    ui.set_section(Section::Updates);
    navigation::go(&ui, Page::Settings, 10);
    press(&menu, Key::DownArrow);
    assert_eq!(ui.get_focus_id(), 11);
    press(&menu, Key::Return);
    assert_eq!(ui.get_page(), Page::About);
    // The rows are read on another thread, so there is nothing to move to yet.
    press(&menu, Key::DownArrow);
    assert_eq!(ui.get_focus_id(), 0);
    press(&menu, Key::Escape);
    assert_eq!(
        (ui.get_page(), ui.get_section(), ui.get_focus_id()),
        (Page::Settings, Section::Updates, 11)
    );
    menu.hide().unwrap();
}

#[test]
fn settings_changes_the_password_in_its_own_view() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    ui.set_section(Section::Security);
    navigation::go(&ui, Page::Settings, 10);
    // The Password row opens the view on the current password.
    press(&menu, Key::Return);
    assert_eq!((ui.get_password_view(), ui.get_focus_id()), (true, 10));
    // The current and the new password typed on the keyboard, Tab moving on,
    // and the repeated one with the first key on the screen.
    for text in ["a", "\t", "1", "\t"] {
        menu.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    }
    for key in [Key::DownArrow, Key::Return] {
        press(&menu, key);
    }
    let masks: Vec<String> = ui.get_masks().iter().map(String::from).collect();
    assert_eq!((ui.get_focus_id(), masks), (13, vec!["•".into(); 3]));
    // Down to Change password. The preview runs no passwd, and every attempt
    // empties the fields.
    for _ in 0..4 {
        press(&menu, Key::DownArrow);
    }
    assert_eq!(ui.get_focus_id(), 57);
    // Each attempt empties the fields and starts again at the first one.
    let change = |expected: &str| {
        ui.set_focus_id(57);
        press(&menu, Key::Return);
        assert_eq!(
            (ui.get_setup_password(), ui.get_setup_note()),
            (3, expected.into())
        );
        assert!(ui.get_masks().iter().all(|mask| mask.is_empty()));
        assert_eq!(ui.get_focus_id(), 10);
    };
    change(t("password.none"));
    change(t("password.current.empty"));
    // Back returns to the row, and leaving the page closes the view.
    press(&menu, Key::Escape);
    assert_eq!(
        (ui.get_page(), ui.get_password_view(), ui.get_focus_id()),
        (Page::Settings, false, crate::password::ROW)
    );
    press(&menu, Key::Return);
    menu.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "x".into() });
    press(&menu, Key::Home);
    assert_eq!((ui.get_page(), ui.get_password_view()), (Page::Home, false));
    assert!(ui.get_masks().iter().all(|mask| mask.is_empty()));
    menu.hide().unwrap();
}

#[test]
fn display_section_moves_through_the_sample_lists() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let screen = menu.global::<Screen>();
    let keys = |keys: &[Key]| keys.iter().for_each(|key| press(&menu, *key));
    // The focus, the screen, resolution and rates shown, and the rate in use.
    let shown = || {
        let outputs = screen.get_outputs();
        let output = outputs.row_data(screen.get_output() as usize).unwrap();
        let size = output.sizes.row_data(screen.get_size() as usize).unwrap();
        let rates: Vec<_> = size.rates.iter().map(String::from).collect();
        let text = format!("{} {} {}", output.name, size.caption, rates.join(" "));
        (ui.get_focus_id(), text, size.slow, size.current)
    };
    // The preview lists the sample: the TV first, at its largest resolution,
    // then the laptop panel in use.
    let row = navigation::row(&ui, Section::Display);
    navigation::go(&ui, Page::Settings, row - 1);
    keys(&[Key::DownArrow, Key::RightArrow]);
    let tv = "HDMI-1 3840x2160 60.00 50.00 30.00 25.00 24.00";
    assert_eq!(shown(), (10, tv.into(), true, -1));
    press(&menu, Key::DownArrow);
    let panel = "eDP-1 1920x1080 60.00 59.97 59.96 59.93";
    assert_eq!(shown(), (11, panel.into(), false, 0));
    // Right onto the rate in use, then back to the TV and down its
    // resolutions, each listed once.
    keys(&[Key::RightArrow, Key::RightArrow, Key::DownArrow]);
    assert_eq!(ui.get_focus_id(), 101);
    keys(&[Key::LeftArrow, Key::LeftArrow, Key::UpArrow]);
    keys(&[Key::RightArrow, Key::DownArrow, Key::DownArrow]);
    keys(&[Key::DownArrow, Key::DownArrow]);
    let small = "HDMI-1 1280x720 60.00 59.94 50.00";
    assert_eq!(shown(), (33, small.into(), false, -1));
    keys(&[Key::RightArrow, Key::LeftArrow, Key::LeftArrow]);
    press(&menu, Key::LeftArrow);
    assert_eq!(
        (ui.get_section(), ui.get_focus_id()),
        (Section::Display, row)
    );
}

#[test]
fn display_asks_to_keep_the_mode_and_goes_back() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let screen = menu.global::<Screen>();
    let keys = |keys: &[Key]| keys.iter().for_each(|key| press(&menu, *key));
    // The seconds left to answer, the focus and the window's message.
    let asked = || (screen.get_left(), ui.get_focus_id(), menu.get_message());
    let none = slint::SharedString::new();
    let back = slint::SharedString::from(t("display.restored"));
    // OK on a rate asks, with the focus on Go back, so that a blind OK on a
    // screen that shows nothing goes back. Keep is left of it and ends it.
    // The preview only pretends to set the mode.
    ui.set_section(Section::Display);
    navigation::go(&ui, Page::Settings, 100);
    press(&menu, Key::Return);
    assert_eq!(asked(), (15, 11, none.clone()));
    keys(&[Key::LeftArrow, Key::Return]);
    assert_eq!(asked(), (0, 10, none.clone()));
    // OK on a resolution, then Go back while the window's timer counts down.
    keys(&[Key::RightArrow, Key::Return, Key::RightArrow]);
    screen.invoke_tick();
    assert_eq!(asked(), (14, 11, none));
    press(&menu, Key::Return);
    assert_eq!(asked(), (0, 10, back.clone()));
    // OK on a screen, then no answer in time.
    menu.set_message("".into());
    press(&menu, Key::Return);
    (0..15).for_each(|_| screen.invoke_tick());
    assert_eq!(asked(), (0, 10, back));
}

#[test]
fn display_question_after_quick_restarts() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let place = || (ui.get_page(), ui.get_section(), ui.get_focus_id());
    // It names the mode in use, in any language.
    ui.set_recovery_mode("1280x800".into());
    for id in ["display.recovery.hint", "display.recovery.yes"] {
        let text = ui.invoke_fill(t(id).into(), "{mode}".into(), ui.get_recovery_mode());
        assert!(text.contains("1280x800") && !text.contains(['{', '}']));
    }
    // Yes has the focus. It and Back go Home.
    for key in [Key::Return, Key::Escape] {
        navigation::go(&ui, Page::Recovery, 0);
        press(&menu, key);
        assert_eq!(place(), (Page::Home, Section::Network, 3));
    }
    // No opens Settings → Display on the first screen, where Down moves on.
    navigation::go(&ui, Page::Recovery, 0);
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!(place(), (Page::Settings, Section::Display, 10));
    press(&menu, Key::DownArrow);
    assert_eq!(place(), (Page::Settings, Section::Display, 11));
}

#[test]
fn dashboard_sections_and_shared_volume() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    press(&menu, Key::UpArrow);
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!(ui.get_page(), Page::Settings);
    ui.invoke_activate(navigation::row(&ui, Section::Sound));
    // Right of the volume are − and +. OK on one changes it.
    for key in [Key::RightArrow, Key::RightArrow, Key::Return] {
        press(&menu, key);
    }
    assert_eq!((ui.get_volume(), ui.get_focus_id()), (65, 12));
    press(&menu, Key::UpArrow);
    assert_eq!(ui.get_focus_id(), navigation::row(&ui, Section::Sound));
    navigation::go(
        &ui,
        Page::Settings,
        navigation::row(&ui, Section::Appearance),
    );
    for key in [Key::RightArrow, Key::RightArrow, Key::Return] {
        press(&menu, key);
    }
    assert_eq!(ui.get_wallpaper(), 1);
    navigation::settings(&menu, Section::Apps);
    for key in [Key::DownArrow, Key::DownArrow] {
        press(&menu, key);
    }
    assert_eq!(ui.get_focus_id(), 12);
    for key in [Key::RightArrow, Key::RightArrow, Key::Return] {
        press(&menu, key);
    }
    assert_eq!(ui.get_chrome_size(), 2);
    press(&menu, Key::Escape);
    ui.invoke_activate(2);
    assert_eq!(ui.get_page(), Page::Panel);
    assert_eq!(ui.get_volume(), 65);
    press(&menu, Key::LeftArrow);
    assert_eq!(ui.get_volume(), 60);
    press(&menu, Key::F8);
    press(&menu, Key::RightArrow);
    assert_eq!(ui.get_page(), Page::Mobile);
    assert_eq!(ui.get_mobile(), 1);
    menu.hide().unwrap();
}

#[test]
fn quick_panel_opens_what_its_rows_show() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let opened = |id| {
        navigation::go(&ui, Page::Panel, id);
        ui.invoke_activate(id);
        assert_eq!(ui.get_page(), Page::Settings);
        let tab = menu.global::<Net>().get_tab();
        (ui.get_section(), ui.get_focus_id(), tab)
    };
    assert_eq!(opened(6), (Section::Bluetooth, 13, 1));
    assert_eq!(opened(4), (Section::Network, 10, 0));
    assert_eq!(opened(5).0, Section::Phones);
    assert_eq!(opened(7).0, Section::Power);
    // The buttons under the rows: Restart asks first.
    navigation::go(&ui, Page::Panel, 8);
    press(&menu, Key::DownArrow);
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));
    menu.hide().unwrap();
}

#[test]
fn only_the_open_panel_asks_for_bluetooth() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let asked = Rc::new(Cell::new(0));
    let count = asked.clone();
    ui.on_check_bluetooth(move || count.set(count.get() + 1));
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    // Input over the page creates what is on it.
    let on = |page| {
        navigation::go(&ui, page, 3);
        let position = LogicalPosition::new(20., 20.);
        menu.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        asked.get()
    };
    assert_eq!([on(Page::Home), on(Page::Panel), on(Page::Home)], [0, 1, 1]);
    menu.hide().unwrap();
}

#[test]
fn volume_icon_has_four_steps() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    let ui = menu.global::<Ui>();
    let steps = [0, 5, 33, 34, 66, 67, 100].map(|volume| {
        ui.set_volume(volume);
        ui.get_loudness()
    });
    assert_eq!(steps, [0, 1, 1, 2, 2, 3, 3]);
    ui.set_silent(true);
    assert_eq!(ui.get_loudness(), 0);
}

#[test]
fn removing_the_last_phone_clears_the_count() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_phones(ModelRc::from([slint::SharedString::from("Phone")].as_slice()));
    ui.set_phones_here(1);
    ui.set_section(Section::Phones);
    navigation::go(&ui, Page::Settings, 11);
    ui.invoke_activate(11);
    assert_eq!((ui.get_phones().row_count(), ui.get_phones_here()), (0, 0));
}

#[test]
fn sound_section_moves_through_the_outputs() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    ui.set_section(Section::Sound);
    navigation::go(&ui, Page::Settings, 10);
    // Where the picture is, the TV, the laptop and Bluetooth, then the switch.
    assert_eq!(ui.get_sounds().row_count(), 4);
    let state = || (ui.get_focus_id(), ui.get_output(), ui.get_sound_now());
    assert_eq!(state(), (10, 0, 1));
    press(&menu, Key::DownArrow);
    press(&menu, Key::DownArrow);
    press(&menu, Key::DownArrow);
    press(&menu, Key::Return);
    assert_eq!(state(), (15, 2, 2));
    press(&menu, Key::DownArrow);
    press(&menu, Key::DownArrow);
    press(&menu, Key::Return);
    assert_eq!(state(), (crate::sound::CLICKS, 2, 2));
    assert_eq!(ui.get_clicks(), 3);
    press(&menu, Key::UpArrow);
    assert_eq!(state(), (16, 2, 2));
    for _ in 0..4 {
        press(&menu, Key::UpArrow);
    }
    assert_eq!(state(), (10, 2, 2));
    press(&menu, Key::DownArrow);
    press(&menu, Key::LeftArrow);
    assert_eq!(
        (ui.get_section(), ui.get_focus_id()),
        (Section::Sound, navigation::row(&ui, Section::Sound))
    );
}

#[test]
fn hold_places_edits_and_deletes_a_site() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let names = |ui: &Ui| -> Vec<String> { ui.get_home().iter().map(|s| s.name.into()).collect() };
    assert_eq!(names(&ui), ["YouTube", "Netflix", "Disney+", "HBO Max", ""]);
    // OK held on the fourth site of "All sites", then put into the first place:
    // the two sites change places.
    crate::navigation::go(&ui, Page::Sites, 3);
    ui.invoke_hold(true);
    assert_eq!(
        (ui.get_page(), ui.get_focus_id(), ui.get_moving()),
        (Page::Home, 10, 3)
    );
    press(&menu, Key::UpArrow);
    assert_eq!(ui.get_focus_id(), 10);
    // Right from the last place goes round to the first.
    for key in [Key::RightArrow, Key::RightArrow] {
        press(&menu, key);
    }
    assert_eq!(ui.get_focus_id(), 7);
    press(&menu, Key::Return);
    assert_eq!(ui.get_moving(), -1);
    assert_eq!(names(&ui), ["HBO Max", "Netflix", "Disney+", "YouTube", ""]);
    // Back held on the second place opens the form on Netflix. Deleting
    // leaves that place free.
    crate::navigation::go(&ui, Page::Home, 8);
    ui.invoke_hold(false);
    assert_eq!((ui.get_page(), ui.get_name().as_str()), (Page::Favorite, "Netflix"));
    ui.invoke_activate(56);
    // The form was opened from the home screen and goes back to that tile.
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Home, 8));
    assert_eq!(ui.get_sites().row_count(), 3);
    assert_eq!(names(&ui), ["HBO Max", "", "Disney+", "YouTube", ""]);
    menu.hide().unwrap();
}

#[test]
fn a_held_mouse_button_places_and_edits_a_site() {
    use i_slint_backend_testing::mock_elapsed_time;
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let button = PointerEventButton::Left;
    let send = |event| menu.window().dispatch_event(event);
    let moved = |x, y| {
        send(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        })
    };
    let down = |x, y| {
        moved(x, y);
        send(WindowEvent::PointerPressed {
            position: LogicalPosition::new(x, y),
            button,
        });
    };
    let up = |x, y| {
        send(WindowEvent::PointerReleased {
            position: LogicalPosition::new(x, y),
            button,
        });
    };
    let wait = |ms| mock_elapsed_time(Duration::from_millis(ms));
    let state = || (ui.get_page(), ui.get_focus_id(), ui.get_moving());
    let names = || -> Vec<String> { ui.get_home().iter().map(|s| s.name.into()).collect() };

    // Held on the second place, it is picked up, and letting go puts it nowhere.
    down(522., 798.);
    wait(500);
    assert_eq!(state(), (Page::Home, 8, -1));
    wait(150);
    assert_eq!(state(), (Page::Home, 8, 1));
    up(522., 798.);
    assert_eq!(state(), (Page::Home, 8, 1));
    // The Settings button is dark now. A click on the first place swaps the two.
    down(700., 100.);
    up(700., 100.);
    assert_eq!(state(), (Page::Home, 8, 1));
    down(230., 798.);
    up(230., 798.);
    assert_eq!(state(), (Page::Home, 7, -1));
    assert_eq!(names(), ["Netflix", "YouTube", "Disney+", "HBO Max", ""]);
    // From "All sites" the page changes under the button.
    crate::navigation::go(&ui, Page::Sites, 0);
    down(814., 274.);
    wait(650);
    assert_eq!(state(), (Page::Home, 9, 2));
    up(814., 274.);
    assert_eq!(state(), (Page::Home, 9, 2));
    // The right button gives up as Back does.
    crate::sleep::back_button(&menu, true);
    crate::sleep::back_button(&menu, false);
    assert_eq!(state(), (Page::Home, 9, -1));

    // Sliding off the tile, a free place and a click pick nothing up.
    down(522., 798.);
    moved(522., 600.);
    wait(650);
    up(522., 600.);
    assert_eq!(state(), (Page::Home, 8, -1));
    down(1398., 798.);
    wait(650);
    assert_eq!(state(), (Page::Home, 11, -1));
    up(1398., 798.);
    assert_eq!(state(), (Page::Sites, 0, -1));
    // The phone clicks without a pause.
    down(230., 274.);
    up(230., 274.);
    wait(650);
    assert_eq!((ui.get_page(), ui.get_moving()), (Page::Browser, -1));

    // The preview acts on keys at once, so the right button is tried without it.
    crate::navigation::go(&ui, Page::Sites, 1);
    ui.set_demo(false);
    crate::sleep::back_button(&menu, true);
    wait(300);
    assert_eq!(ui.get_page(), Page::Sites);
    crate::sleep::back_button(&menu, false);
    assert_eq!(ui.get_page(), Page::Home);
    crate::navigation::go(&ui, Page::Home, 7);
    crate::sleep::back_button(&menu, true);
    wait(650);
    let form = || (ui.get_page(), ui.get_name().to_string());
    assert_eq!(form(), (Page::Favorite, "Netflix".to_string()));
    crate::sleep::back_button(&menu, false);
    assert_eq!(form(), (Page::Favorite, "Netflix".to_string()));
    menu.hide().unwrap();
}

#[test]
fn a_mouse_button_held_while_something_comes_up_leaves_that_alone() {
    use i_slint_backend_testing::mock_elapsed_time;
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let wait = |ms| mock_elapsed_time(Duration::from_millis(ms));
    let state = || (ui.get_page(), ui.get_focus_id(), ui.get_moving());
    let back = |down| crate::sleep::back_button(&menu, down);

    // The left button on the second place, with the home screen still there
    // under the Power question.
    let position = LogicalPosition::new(522., 798.);
    let button = PointerEventButton::Left;
    let send = |event| menu.window().dispatch_event(event);
    send(WindowEvent::PointerMoved { position });
    send(WindowEvent::PointerPressed { position, button });
    wait(300);
    crate::navigation::go(&ui, Page::Power, 0);
    // The event loop takes note of the page long before the time is up. One
    // jump of the test's clock would fire the timer first.
    wait(10);
    assert_eq!(state(), (Page::Power, 0, -1));
    wait(650);
    assert_eq!(state(), (Page::Power, 0, -1));
    send(WindowEvent::PointerReleased { position, button });
    // The quick panel's focus ids are no places.
    crate::navigation::go(&ui, Page::Panel, 8);
    ui.invoke_hold(false);
    assert_eq!(state(), (Page::Panel, 8, -1));

    // The right button let go over a question does not answer it.
    ui.set_demo(false);
    crate::navigation::go(&ui, Page::Home, 7);
    back(true);
    crate::navigation::go(&ui, Page::Power, 0);
    back(false);
    assert_eq!(state(), (Page::Power, 0, -1));
    crate::navigation::go(&ui, Page::Home, 7);
    back(true);
    ui.set_update_waiting(true);
    assert!(ui.get_update_notice());
    back(false);
    assert!(ui.get_update_notice());
    assert_eq!(state(), (Page::Home, 7, -1));
    ui.set_update_waiting(false);
    ui.set_demo(true);

    // The low memory warning can lead away from a site being placed.
    let names = || -> Vec<String> { ui.get_home().iter().map(|s| s.name.into()).collect() };
    let before = names();
    ui.set_moving(1);
    crate::navigation::go(&ui, Page::Switcher, 0);
    ui.invoke_activate(0);
    assert_eq!((names(), ui.get_moving()), (before, -1));
    assert_ne!(ui.get_page(), Page::Switcher);
    menu.hide().unwrap();
}

#[test]
fn edit_and_save_a_favorite_in_preview() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    // The last home tile leads to all sites, whose last tile adds one.
    ui.invoke_activate(12);
    assert_eq!(ui.get_page(), Page::Sites);
    ui.invoke_activate(4);
    assert_eq!(ui.get_page(), Page::Favorite);
    assert_eq!(ui.get_letters().row_count(), 40);
    ui.set_address("file:///tmp".into());
    ui.invoke_activate(7);
    assert_eq!(ui.get_sites().row_count(), 4);
    assert_eq!(ui.get_page(), Page::Favorite);
    ui.set_address("example.org".into());
    press(&menu, Key::Tab);
    ui.set_name("Čaj".into());
    press(&menu, Key::Backspace);
    assert_eq!(ui.get_name(), "Ča");
    ui.invoke_activate(50);
    assert_eq!(ui.get_letters().row_count(), 40);
    ui.invoke_activate(9);
    assert_eq!(ui.get_name(), "Čaě");
    ui.invoke_activate(7);
    assert_eq!(ui.get_page(), Page::Sites);
    assert_eq!(ui.get_sites().row_count(), 5);
    assert_eq!(ui.get_sites().row_data(4).unwrap().initials, "Č");
    // It takes the free fifth place on the home screen.
    assert_eq!(ui.get_home().row_data(4).unwrap().initials, "Č");
    // The new site and the tile that adds one end the first row of six.
    // Right from that tile goes round to the row's start, Left back to it.
    for key in [Key::RightArrow, Key::RightArrow] {
        press(&menu, key);
    }
    assert_eq!(ui.get_focus_id(), 0);
    press(&menu, Key::LeftArrow);
    assert_eq!(ui.get_focus_id(), 5);
    press(&menu, Key::Return);
    assert_eq!(ui.get_page(), Page::Favorite);
    menu.hide().unwrap();
}

#[test]
#[ignore = "Needs WSLg and PC_TV_MEDIA_ROOT with the test Videos and Pictures directories"]
fn play_local_media_in_one_window() {
    let root = std::env::var("PC_TV_MEDIA_ROOT").unwrap();
    assert!(
        std::path::Path::new(&root)
            .join("Videos/Květina.mp4")
            .exists()
    );
    let menu = dashboard(false).unwrap();
    menu.show().unwrap();
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let stage = Rc::new(Cell::new(0));
    let current = stage.clone();
    let started = std::time::Instant::now();
    let transition = Cell::new(started);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(100),
        move || {
            let menu = weak.unwrap();
            let ui = menu.global::<Ui>();
            let media = menu.global::<Media>();
            if started.elapsed() > Duration::from_secs(30) {
                eprintln!(
                    "Stopped at step {} on {:?}: {}",
                    current.get(),
                    ui.get_page(),
                    menu.get_message()
                );
                slint::quit_event_loop().unwrap();
                return;
            }
            let step = current.get();
            match step {
                0 => ui.invoke_activate(6),
                1 if ui.get_page() == Page::Files && media.get_count() >= 2 => {
                    let i = media
                        .get_files()
                        .iter()
                        .position(|f| f.name == "Pictures")
                        .unwrap();
                    ui.invoke_activate(20 + i as i32);
                }
                2 if media.get_count() == 3 && media.get_files().iter().all(|f| f.loaded) => {
                    snapshot(&menu, "real-files");
                    ui.invoke_activate(13);
                    assert_eq!(ui.get_page(), Page::List);
                    press(&menu, Key::DownArrow);
                    press(&menu, Key::Return);
                }
                3 if ui.get_page() == Page::Photos && media.get_ready() => {
                    snapshot(&menu, "real-photo");
                    press(&menu, Key::RightArrow);
                }
                4 if media.get_ready() && media.get_detail() == "Fotka 2 z 3" => {
                    press(&menu, Key::Escape);
                    assert_eq!(ui.get_page(), Page::List);
                    assert_eq!(ui.get_focus_id(), 21);
                    press(&menu, Key::Home);
                    ui.invoke_activate(4);
                }
                5 if media.get_count() > 0
                    && media.get_files().iter().any(|f| f.name == "Květina.mp4") =>
                {
                    press(&menu, Key::Return);
                }
                6 if ui.get_page() == Page::Video && media.get_ready() && !media.get_controls() => {
                    // Leave time for the software snapshot on a short test clip.
                    media.invoke_seek(0.);
                    transition.set(std::time::Instant::now());
                }
                7 if transition.get().elapsed() > Duration::from_millis(450) => {
                    assert_eq!(ui.get_page(), Page::Video);
                    assert!(ui.get_playing());
                    snapshot(&menu, "real-video-hidden");
                    press(&menu, Key::Return);
                    assert!(media.get_controls());
                    assert!(ui.get_playing());
                    transition.set(std::time::Instant::now());
                }
                8 if transition.get().elapsed() > Duration::from_millis(220) => {
                    assert_eq!(ui.get_page(), Page::Video);
                    assert!(media.get_controls());
                    assert_eq!(ui.get_focus_id(), 0);
                    press(&menu, Key::Return);
                    assert!(!ui.get_playing());
                    snapshot(&menu, "real-video");
                    transition.set(std::time::Instant::now());
                }
                9 if transition.get().elapsed() > Duration::from_millis(3400) => {
                    assert!(media.get_controls());
                    press(&menu, Key::Escape);
                    assert_eq!(ui.get_page(), Page::List);
                    assert_eq!(ui.get_focus_id(), 20);
                    assert!(!media.get_ready());
                    press(&menu, Key::Home);
                    ui.invoke_activate(5);
                }
                10 if media.get_count() == 3 && ui.get_page() == Page::List => {
                    press(&menu, Key::Return);
                }
                11 if media.get_ready() && ui.get_page() == Page::Photos => {
                    press(&menu, Key::Return);
                    assert!(ui.get_playing());
                }
                12 if media.get_ready() && media.get_detail() == "Fotka 2 z 3" => {
                    assert!(!media.get_controls());
                    menu.window().dispatch_event(WindowEvent::PointerMoved {
                        position: LogicalPosition::new(280., 220.),
                    });
                    assert!(media.get_controls());
                    press(&menu, Key::Home);
                    assert_eq!(ui.get_page(), Page::Home);
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            current.set(step + 1);
        },
    );
    slint::run_event_loop().unwrap();
    assert_eq!(stage.get(), 13);
}

pub(crate) fn snapshot(menu: &MenuWindow, name: &str) {
    let image = menu.window().take_snapshot().unwrap();
    let dir = std::path::Path::new("../../target");
    std::fs::create_dir_all(dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(image.as_bytes())
        .unwrap();
}

#[test]
#[ignore = "Needs WSLg and Google Chrome, only uses loopback test content"]
fn chrome_in_window() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    let profile = tempfile::tempdir().unwrap();
    thread::spawn(move || {
        for mut socket in server.incoming().flatten() {
            let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
            let mut request = [0; 1024];
            if socket.read(&mut request).is_err() {
                continue;
            }
            let body = r#"<!doctype html><meta charset=utf-8><style>body{background:#123d68;color:white;font:36px sans-serif;margin:50px}input{font:36px sans-serif;width:550px;height:80px}</style><input placeholder="Napište do pole" oninput="if(this.value==='Český text')document.body.style.background='#146745'"><h1>PC TV · Chrome</h1>Test stránky v okně Slintu"#;
            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.show().unwrap();
    browser.open_profile(&menu, &url, profile.path().to_path_buf());
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let result = Rc::new(Cell::new(false));
    let done = result.clone();
    let started = std::time::Instant::now();
    let mut step = 0;
    let mut holding = false;
    let mut next = started;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(100),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            if started.elapsed() > Duration::from_secs(26) {
                eprintln!("Chrome timeout at {step}: {}", web.get_status());
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            if !web.get_ready() || std::time::Instant::now() < next {
                return;
            }
            let Some(pixels) = web.get_frame().to_rgba8_premultiplied() else {
                return;
            };
            let pixel = pixels.as_slice()[650 * 1280 + 20];
            let typed = pixel.g > 90 && pixel.b < 90;
            // Exercise a real press/release interval instead of setting toolbar state.
            if matches!(step, 1 | 2 | 6 | 7 | 8) && !holding {
                if (step == 1 || step == 8) && !typed || step == 2 && typed {
                    return;
                }
                if step == 1 {
                    snapshot(&menu, "chrome");
                }
                if step == 2 {
                    snapshot(&menu, "chrome-tabs");
                }
                if step == 6 {
                    snapshot(&menu, "chrome-menu");
                }
                if step == 7 {
                    snapshot(&menu, "chrome-profile");
                }
                menu.window().dispatch_event(WindowEvent::KeyPressed {
                    text: Key::Escape.into(),
                });
                holding = true;
                next = std::time::Instant::now() + Duration::from_millis(800);
                return;
            }
            if holding {
                if web.get_area() != WebArea::Toolbar {
                    return;
                }
                menu.window().dispatch_event(WindowEvent::KeyReleased {
                    text: Key::Escape.into(),
                });
                holding = false;
            }
            match step {
                0 if pixel.b > 90 && pixel.r < 50 => {
                    // Move focus from the address bar back to the page before typing.
                    for position in [
                        LogicalPosition::new(500., 64.),
                        LogicalPosition::new(192., 210.),
                    ] {
                        let button = PointerEventButton::Left;
                        menu.window()
                            .dispatch_event(WindowEvent::PointerPressed { position, button });
                        menu.window()
                            .dispatch_event(WindowEvent::PointerReleased { position, button });
                    }
                    menu.window().dispatch_event(WindowEvent::KeyPressed {
                        text: "Český text".into(),
                    });
                }
                1 if typed => {
                    for _ in 0..3 {
                        press(&menu, Key::RightArrow);
                    }
                    snapshot(&menu, "chrome-tools");
                    press(&menu, Key::Return);
                }
                2 if !typed => {
                    press(&menu, Key::UpArrow);
                    press(&menu, Key::LeftArrow);
                }
                3 if typed && web.get_area() == WebArea::Tabs => {
                    snapshot(&menu, "chrome-switch");
                    press(&menu, Key::RightArrow);
                }
                4 if !typed && web.get_area() == WebArea::Tabs => {
                    press(&menu, Key::DownArrow);
                    for _ in 0..4 {
                        press(&menu, Key::RightArrow);
                    }
                    press(&menu, Key::Return);
                }
                5 => press(&menu, Key::DownArrow),
                6 => {
                    press(&menu, Key::LeftArrow);
                    press(&menu, Key::Return);
                }
                7 => {
                    press(&menu, Key::LeftArrow);
                    press(&menu, Key::Return);
                }
                8 if typed => {
                    for _ in 0..7 {
                        press(&menu, Key::RightArrow);
                    }
                    press(&menu, Key::Return);
                    done.set(menu.global::<Ui>().get_page() == Page::Home);
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            step += 1;
            next = std::time::Instant::now() + Duration::from_millis(800);
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

// Match an actual line in the captured browser image, independent of page CSS.
fn orange_ring(
    frame: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    rows: std::ops::Range<usize>,
) -> bool {
    let width = frame.width() as usize;
    frame.as_slice()[rows.start * width..rows.end * width]
        .chunks_exact(width)
        .any(|row| {
            row.iter()
                .filter(|p| (p.r, p.g, p.b) == (255, 146, 43))
                .count()
                > 70
        })
}

#[test]
#[ignore = "Needs WSLg, Xvfb and Google Chrome, only uses a local test file"]
fn chrome_arrows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("remote.html");
    std::fs::write(&path, r#"<!doctype html><meta charset=utf-8><title>PC TV · Ovladač</title>
        <style>body{background:#123d68;color:white;font:36px sans-serif;margin:50px}
        button,input{font:32px sans-serif;padding:20px;margin:12px}
        :focus{outline:none}</style>
        <h1>Ovládání šipkami</h1>
        <button autofocus>První</button><button onclick="document.body.style.background='#146745'">Druhé</button>
        <br><input placeholder="Napište do pole" oninput="if(this.value==='OK'){setTimeout(()=>{let end=document.querySelector('footer');end.focus();end.scrollIntoView()},150)}">
        <footer tabindex="-1" style="background:#854040;height:100vh;margin:200vh -50px -50px;display:grid;place-items:center">Konec stránky</footer>"#).unwrap();
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.show().unwrap();
    browser.open_profile(
        &menu,
        &format!("file://{}", path.display()),
        dir.path().join("profile"),
    );
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let result = Rc::new(Cell::new(false));
    let done = result.clone();
    let start = std::time::Instant::now();
    let mut next = start;
    let mut step = 0;
    let mut repeats = 0u32;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(100),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            if start.elapsed() > Duration::from_secs(20) {
                eprintln!("Navigation stopped at {step}, repeat {repeats}");
                snapshot(&menu, "chrome-remote-timeout");
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            if !web.get_ready() || std::time::Instant::now() < next {
                return;
            }
            let Some(pixels) = web.get_frame().to_rgba8_premultiplied() else {
                return;
            };
            let pixel = pixels.as_slice()[650 * 1280 + 20];
            // Simulate key repeat longer than the Back hold threshold. The green
            // page above the red footer must come into view before we scroll back.
            if step == 5 && repeats < 20 {
                if web.get_area() != WebArea::Page || (repeats == 0 && pixel.r <= 110) {
                    return;
                }
                if repeats == 10 && pixels.as_slice()[180 * 1280 + 20].g < 90 {
                    return;
                }
                let key = if repeats < 10 {
                    Key::UpArrow
                } else {
                    Key::DownArrow
                };
                menu.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
                repeats += 1;
                if repeats.is_multiple_of(10) {
                    menu.window()
                        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
                    next = std::time::Instant::now() + Duration::from_millis(400);
                }
                return;
            }
            match step {
                0 if pixel.b > 90 && pixel.r < 50 => press(&menu, Key::RightArrow),
                1 if orange_ring(&pixels, 290..430) => {
                    snapshot(&menu, "chrome-right");
                    press(&menu, Key::Return);
                }
                2 if pixel.g > 90 && pixel.b < 90 => press(&menu, Key::DownArrow),
                3 => {
                    snapshot(&menu, "chrome-down");
                    press(&menu, Key::Return);
                }
                4 => menu
                    .window()
                    .dispatch_event(WindowEvent::KeyPressed { text: "OK".into() }),
                5 if pixel.r > 110 && pixel.g < 80 => {
                    menu.window().dispatch_event(WindowEvent::KeyPressed {
                        text: Key::Escape.into(),
                    });
                }
                6 if web.get_area() == WebArea::Toolbar && pixel.r > 110 && pixel.g < 80 => {
                    snapshot(&menu, "chrome-bottom");
                    menu.window().dispatch_event(WindowEvent::KeyReleased {
                        text: Key::Escape.into(),
                    });
                    // The initial toolbar action is the address bar.
                    press(&menu, Key::Return);
                }
                7 => {
                    menu.window().dispatch_event(WindowEvent::KeyPressed {
                        text: "chrome://settings/".into(),
                    });
                    press(&menu, Key::Return);
                }
                8 if pixel.r < 80 => {
                    menu.window().dispatch_event(WindowEvent::KeyPressed {
                        text: Key::Escape.into(),
                    });
                }
                9 if web.get_area() == WebArea::Toolbar => {
                    // A repeating key must not skip the toolbar.
                    menu.window().dispatch_event(WindowEvent::KeyPressed {
                        text: Key::Escape.into(),
                    });
                    menu.window().dispatch_event(WindowEvent::KeyReleased {
                        text: Key::Escape.into(),
                    });
                    snapshot(&menu, "chrome-settings-tools");
                }
                10 if web.get_area() == WebArea::Toolbar => press(&menu, Key::UpArrow),
                11 if web.get_area() == WebArea::Tabs => press(&menu, Key::Return),
                12 if web.get_area() == WebArea::Page => press(&menu, Key::Escape),
                13 if web.get_area() == WebArea::Page => {
                    press(&menu, Key::Home);
                    done.set(menu.global::<Ui>().get_page() == Page::Home);
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            step += 1;
            next = std::time::Instant::now() + Duration::from_millis(500);
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

#[test]
#[ignore = "Needs WSLg, Xvfb and Google Chrome, only uses a local test file"]
fn chrome_escape_leaves_dropdown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fields.html");
    std::fs::write(&path, r#"<!doctype html><meta charset=utf-8><title>PC TV · Formulář</title>
        <style>body{background:#172438;color:white;font:28px sans-serif;margin:50px}
        textarea,input,select,aside{display:block;width:550px;box-sizing:border-box;font:26px sans-serif;padding:16px;margin:12px 0}
        aside{position:absolute;background:#fff;color:#222;display:none}
        #clear{position:absolute;top:104px;left:540px;font:28px sans-serif}</style>
        Vyhledávání<textarea rows="1" id="query" autofocus role="combobox" autocomplete="off" aria-controls="options"></textarea>
        <button id="clear" onclick="document.querySelector('#query').value=''">×</button>
        <aside id="options" role="listbox"><div id="one" role="option">První návrh</div><div role="option">Druhý návrh</div></aside>
        Kategorie<select id="category"><option>Filmy</option><option>Seriály</option></select>
        Název<input id="title">
        <script>
        const query = document.querySelector('#query'), list = document.querySelector('#options');
        function mark(red) { document.body.style.background = 'rgb('+red+',50,70)'; }
        function suggest() { list.style.display='block'; query.setAttribute('aria-activedescendant','one'); mark(80); }
        query.onfocus=()=>mark(50);
        query.oninput=suggest;
        query.onkeydown=e=>{
            if(e.key==='Escape'){ list.style.display='none'; query.removeAttribute('aria-activedescendant'); mark(110); }
            if(e.key==='ArrowDown'){ e.preventDefault(); suggest(); }
        };
        const category=document.querySelector('#category');
        category.onfocus=()=>mark(140);
        document.querySelector('#title').onfocus=()=>mark(category.selectedIndex===0 && query.value==='kino' ? 170 : 190);
        document.querySelector('#title').onkeydown=e=>{ if(e.key==='Enter')location.href='results.html'; };
        </script>"#).unwrap();
    std::fs::write(dir.path().join("results.html"), r#"<!doctype html><meta charset=utf-8><title>PC TV · Výsledky</title>
        <style>
          body{background:rgb(200,50,70);margin:80px}a{color:white;font:36px sans-serif;outline:none}
          section{overflow:hidden;width:200px;height:228px;margin-top:24px}
          article{position:relative;z-index:1000;background:#172438;height:228px}
        </style>
        <a autofocus href="fields.html" onfocus="document.body.style.background='rgb(210,50,70)'">Zpět na vyhledávání</a>
        <section><a href="fields.html" onfocus="document.body.style.background='rgb(220,50,70)'"><article>Film</article></a></section>"#).unwrap();
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.show().unwrap();
    browser.open_profile(
        &menu,
        &format!("file://{}", path.display()),
        dir.path().join("profile"),
    );
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let result = Rc::new(Cell::new(false));
    let done = result.clone();
    let start = std::time::Instant::now();
    let mut step = 0;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(450),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            if start.elapsed() > Duration::from_secs(12) {
                eprintln!("Dropdown navigation stopped at {step}");
                snapshot(&menu, "chrome-dropdown-error");
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            let Some(pixels) = web.get_frame().to_rgba8_premultiplied() else {
                return;
            };
            if web.get_area() != WebArea::Page {
                return;
            }
            let pixel = pixels.as_slice()[650 * 1280 + 20];
            match (step, pixel.r) {
                (0, 50) => menu.window().dispatch_event(WindowEvent::KeyPressed {
                    text: "kino".into(),
                }),
                (1, 80) if orange_ring(&pixels, 305..380) => {
                    snapshot(&menu, "chrome-suggestion");
                    press(&menu, Key::Escape);
                }
                (2, 110) => press(&menu, Key::DownArrow),
                (3, 140) if orange_ring(&pixels, 315..440) => {
                    snapshot(&menu, "chrome-below-search");
                    press(&menu, Key::Return);
                }
                (4, 140) => {
                    snapshot(&menu, "chrome-dropdown");
                    press(&menu, Key::Escape);
                }
                (5, 140) => press(&menu, Key::DownArrow),
                (6, 170) if orange_ring(&pixels, 460..585) => {
                    snapshot(&menu, "chrome-next-field");
                    press(&menu, Key::Escape);
                }
                (7, 170) => press(&menu, Key::UpArrow),
                (8, 140) => press(&menu, Key::Tab),
                (9, 170) => press(&menu, Key::Return),
                (10, 210) if orange_ring(&pixels, 120..350) => {
                    snapshot(&menu, "chrome-focused-link");
                    press(&menu, Key::Tab);
                }
                // The card clips child outlines. Require both the top and the bottom edge.
                (11, 220) if orange_ring(&pixels, 235..285) && orange_ring(&pixels, 490..555) => {
                    snapshot(&menu, "chrome-clipped-card");
                    web.invoke_close();
                    done.set(true);
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            step += 1;
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

#[test]
#[ignore = "Needs WSLg with Linux device counters"]
fn render_device_and_timeline() {
    let menu = dashboard(false).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    ui.set_section(Section::Device);
    navigation::go(&ui, Page::Settings, 10);
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_secs(3), move || {
        let window = weak.unwrap();
        let view = window.global::<Device>();
        assert!(view.get_cpu() >= 0.);
        assert!(view.get_tasks().row_count() > 0);
        println!("GPU {} {}%", view.get_card_name(), view.get_graphics());
        snapshot(&window, "device");
        let ui = window.global::<Ui>();
        ui.set_demo(true);
        let media = window.global::<Media>();
        media.set_progress(0.864);
        media.set_position("44:36".into());
        media.set_duration("51:38".into());
        navigation::go(&ui, Page::Video, 1);
        snapshot(&window, "timeline-small");
        press(&window, Key::UpArrow);
        let weak = window.as_weak();
        slint::Timer::single_shot(Duration::from_millis(240), move || {
            snapshot(&weak.unwrap(), "timeline-large");
            slint::quit_event_loop().unwrap();
        });
    });
    slint::run_event_loop().unwrap();
}

#[test]
#[ignore = "Requires a graphical session"]
fn render_design() {
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_millis(650), move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        for (page, id, name) in [
            (Page::Home, 3, "home"),
            (Page::Panel, 0, "panel"),
            (Page::Favorite, 0, "favorite"),
            (Page::Switcher, 0, "apps"),
            (Page::Video, 0, "video"),
            (Page::Files, 0, "files"),
            (Page::Browser, 0, "browser"),
            (Page::List, 1, "list"),
            (Page::Photos, 0, "photos"),
            (Page::Power, 0, "shutdown"),
            (Page::Recovery, 0, "recovery"),
            (Page::Force, 0, "force-close"),
            (Page::Sleep, 0, "countdown"),
            (Page::Pairing, 0, "pair"),
        ] {
            if page == Page::Favorite {
                navigation::go(&ui, Page::Home, 12);
                ui.invoke_activate(12);
            }
            navigation::go(&ui, page, id);
            snapshot(&menu, name);
        }
        for (section, id, name) in [
            (Section::Sound, 10, "sound"),
            (Section::Appearance, 10, "appearance"),
            (Section::Language, 10, "language"),
            (Section::Phones, 10, "phones"),
            (Section::Network, 10, "network"),
            (Section::Bluetooth, 13, "bluetooth"),
            (Section::Device, 10, "memory"),
            (Section::Updates, 10, "updates"),
            (Section::Power, 11, "power"),
            (Section::Apps, 10, "settings-apps"),
            (Section::Security, 10, "security"),
            (Section::Display, 30, "display"),
        ] {
            ui.set_section(section);
            navigation::go(&ui, Page::Settings, id);
            snapshot(&menu, name);
        }
        for (mobile, name) in ["pin", "phone", "pad", "keyboard", "wake"]
            .into_iter()
            .enumerate()
        {
            ui.set_mobile(mobile as i32);
            navigation::go(&ui, Page::Mobile, 0);
            snapshot(&menu, name);
        }
        ui.set_section(Section::Display);
        navigation::go(&ui, Page::Settings, 100);
        ui.invoke_activate(100);
        snapshot(&menu, "display-keep");
        ui.set_section(Section::Language);
        navigation::go(&ui, Page::Settings, 11);
        ui.invoke_activate(11);
        snapshot(&menu, "language-en");
        navigation::go(&ui, Page::Home, 3);
        snapshot(&menu, "home-en");
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
}

#[test]
#[ignore = "Needs WSLg, Xvfb and Google Chrome, only uses local test files"]
fn chrome_window_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("parent.html");
    std::fs::write(&path, r#"<body style="background:rgb(50,60,80)">
        <script>onmessage=()=>document.body.style.background='rgb(90,60,80)'</script>
        <button autofocus onclick="window.open('child.html','_blank','popup,width=600,height=400')">Popup</button>"#).unwrap();
    std::fs::write(
        dir.path().join("child.html"),
        r#"<body style="background:rgb(180,50,80)">Child<script>opener.postMessage('started','*')</script>"#,
    )
    .unwrap();
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.show().unwrap();
    browser.open_profile(
        &menu,
        &format!("file://{}", path.display()),
        dir.path().join("profile"),
    );
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let result = Rc::new(Cell::new(false));
    let done = result.clone();
    let start = std::time::Instant::now();
    let mut step = 0;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(450),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            if start.elapsed() > Duration::from_secs(16) {
                eprintln!("Window confirmation stopped at {step}");
                snapshot(&menu, "chrome-window-error");
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            let Some(pixels) = web.get_frame().to_rgba8_premultiplied() else {
                return;
            };
            if web.get_area() != WebArea::Page {
                return;
            }
            let pixel = pixels.as_slice()[650 * 1280 + 20];

            let pending = web.get_pending() != 0;
            // The child posts a message on load. The opener is red=50 until that
            // happens, red=32 under Chrome's pause overlay and red=90 afterwards.
            match (step, pixel.r, pending, web.get_allow()) {
                (0, 50, false, _) => press(&menu, Key::Return),
                (1, 32 | 50, true, false) => {
                    snapshot(&menu, "chrome-window-confirm");
                    press(&menu, Key::Return);
                }
                (2, 50, false, _) => press(&menu, Key::Return),
                (3, 32 | 50, true, false) => press(&menu, Key::RightArrow),
                (4, 32 | 50, true, true) => press(&menu, Key::Return),
                (5, 180, false, _) => web.invoke_key("w".into(), true, false, false),
                (6, 90, false, _) => web.invoke_key("n".into(), true, false, false),
                (7, 90, true, false) => press(&menu, Key::Escape),
                (8, 90, false, _) => {
                    web.invoke_close();
                    done.set(true);
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            step += 1;
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

#[test]
#[ignore = "Needs WSLg, Xvfb and Google Chrome, uses two HTTP origins on loopback"]
fn chrome_blank_target_confirmation() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let dir = tempfile::tempdir().unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let url = format!("http://127.0.0.1:{port}/");
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for mut socket in server.incoming().flatten() {
            let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
            let mut request = [0; 1024];
            if socket.read(&mut request).unwrap_or_default() == 0 {
                continue;
            }
            let body = if request.starts_with(b"GET /child ") {
                let _ = tx.send(());
                "<body style='background:rgb(180,50,80)'>Child".to_string()
            } else if request.starts_with(b"GET / ") {
                format!(
                    r#"<body style="background:rgb(50,60,80);font:32px sans-serif">
                    <a autofocus target="_blank" rel="noopener noreferrer" href="http://localhost:{port}/child">Open link</a>
                    <button onclick="window.open('http://localhost:{port}/child','_blank')">Open via script</button>
                    <a href="/same">Same tab</a>"#
                )
            } else {
                "<body style='background:rgb(100,50,80)'>Same tab".to_string()
            };
            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.show().unwrap();
    browser.open_profile(&menu, &url, dir.path().join("profile"));
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let result = Rc::new(Cell::new(false));
    let done = result.clone();
    let start = std::time::Instant::now();
    let mut step = 0;
    let mut requests = 0;
    let popups = browser.popup_policy();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(450),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            if start.elapsed() > Duration::from_secs(25) {
                eprintln!("Tab confirmation stopped at {step}");
                snapshot(&menu, "chrome-tab-error");
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            let Some(pixels) = web.get_frame().to_rgba8_premultiplied() else {
                return;
            };
            if web.get_area() != WebArea::Page {
                return;
            }
            let pixel = pixels.as_slice()[650 * 1280 + 20];

            let pending = web.get_pending() != 0;

            // Neither rejecting an ordinary _blank link nor rejecting window.open
            // should contact the destination. Only step 7 grants permission.
            requests += rx.try_iter().count();
            if requests > usize::from(step > 7) {
                eprintln!("Unexpected destination request at step {step}");
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            match (step, pixel.r, pending, web.get_allow()) {
                (0, 50, false, _) => {
                    popups.set_blocked(true);
                    press(&menu, Key::Return);
                }
                (1, 50, false, _) => {
                    popups.set_blocked(false);
                    web.invoke_shortcut(5);
                }
                (2, r, false, _) if r != 50 => web.invoke_shortcut(7),
                (3, 50, false, _) => press(&menu, Key::Return),
                (4, _, true, false) if web.get_tab_prompt() => press(&menu, Key::Return),
                (5, 50, false, _) => press(&menu, Key::Return),
                // Writing the picture takes longer than a tick, so the next step
                // follows at once. Here that is a key for the menu, not for Chrome.
                (6, _, true, false) => {
                    snapshot(&menu, "chrome-tab-confirm");
                    press(&menu, Key::RightArrow);
                }
                (7, _, true, true) => press(&menu, Key::Return),
                (8, 180, false, _) if requests == 1 => web.invoke_shortcut(7),
                (9, 50, false, _) => press(&menu, Key::Tab),
                (10, 50, false, _) => press(&menu, Key::Return),
                (11, _, true, false) => popups.set_blocked(true),
                // The old prompt disappears. Retry the script, then verify Ctrl+T and same-tab navigation.
                (12, 50, false, _) => press(&menu, Key::Return),
                (13, 50, false, _) => {
                    web.invoke_shortcut(5);
                }
                (14, r, false, _) if r != 50 => web.invoke_shortcut(7),
                (15, 50, false, _) => press(&menu, Key::Tab),
                (16, 50, false, _) => press(&menu, Key::Return),
                (17, 100, false, _) => {
                    web.invoke_close();
                    done.set(true);
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            step += 1;
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

fn chrome_surface_color(menu: &MenuWindow) -> Option<u8> {
    use x11rb::protocol::xproto::*;
    let parent = chrome::surface::parent(menu)?;
    let (host, _) = x11rb::connect(None).ok()?;
    let size = menu.window().size();
    for window in host.query_tree(parent).ok()?.reply().ok()?.children {
        let g = host.get_geometry(window).ok()?.reply().ok()?;
        if u32::from(g.width) == size.width
            && u32::from(g.height) == size.height
            && host
                .get_window_attributes(window)
                .ok()?
                .reply()
                .ok()?
                .map_state
                == MapState::VIEWABLE
        {
            let pixel = |x| {
                host.get_image(
                    ImageFormat::Z_PIXMAP,
                    window,
                    x,
                    (g.height / 2) as i16,
                    1,
                    1,
                    u32::MAX,
                )
                .ok()?
                .reply()
                .ok()?
                .data
                .get(2)
                .copied()
            };
            let left = pixel(2)?;
            return (pixel(g.width as i16 - 3)? == left).then_some(left);
        }
    }
    None
}

#[test]
#[ignore = "Needs WSLg and Chrome. Check the actual rendered overlay, including F11"]
fn chrome_fullscreen_overlay() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("presentation.html");
    std::fs::write(&path, r#"<!doctype html>
        <style>body{background:rgb(22,72,120)}section:fullscreen{background:rgb(70,50,80)}</style>
        <section><button autofocus onclick="this.parentNode.requestFullscreen()">Present</button></section>"#).unwrap();
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.show().unwrap();
    browser.open_profile(
        &menu,
        &format!("file://{}", path.display()),
        dir.path().join("profile"),
    );
    let timer = slint::Timer::default();
    let weak = menu.as_weak();
    let done = Rc::new(Cell::new(false));
    let result = done.clone();
    let start = std::time::Instant::now();
    let mut step = 0;
    menu.global::<Ui>().set_chrome_clock(false);
    let mut overlay = Vec::new();
    let mut clock_visible = Vec::new();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(850),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            if start.elapsed() > Duration::from_secs(17) {
                eprintln!("fullscreen timeout at {step}");
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            let Some(pixels) = web.get_frame().to_rgba8_premultiplied() else {
                return;
            };
            let width = pixels.width() as usize;
            let height = pixels.height() as usize;
            let page = pixels.as_slice()[(height - 70) * width + 20].r;
            let top = pixels.as_slice()[12 * width + 300].r;
            if !match step {
                0 | 2 | 4 => page == 22 && top != 22,
                1 => {
                    web.get_fullscreen() && (page == 70 || chrome_surface_color(&menu) == Some(70))
                }
                3 => top == 22,
                _ => false,
            } {
                return;
            }
            let shot = menu.window().take_snapshot().unwrap();
            let w = shot.width() as usize;
            let scale = menu.global::<Ui>().get_s() as f64;
            let px = |value: f64| (value * scale) as usize;
            let white = (0..px(60.))
                .flat_map(|y| y * w + w - px(60.)..y * w + w)
                .any(|i| shot.as_slice()[i].r > 210);
            overlay.push(white);
            if step == 1 || step == 3 {
                // In-page presentation with the clock off, then Chrome F11 with it on.
                clock_visible.push(
                    (px(39.)..px(102.))
                        .flat_map(|y| y * w + w - px(270.)..y * w + w - px(69.))
                        .any(|i| shot.as_slice()[i].r > 215),
                );
            }
            snapshot(&menu, &format!("fullscreen-{step}"));
            match step {
                0 => press(&menu, Key::Return),
                1 => press(&menu, Key::Escape),
                2 | 3 => {
                    menu.global::<Ui>().set_chrome_clock(true);
                    press(&menu, Key::F11);
                }
                _ => {
                    eprintln!("overlay visible {overlay:?}");
                    done.set(
                        overlay == [true, false, true, false, true]
                            && clock_visible == [false, true],
                    );
                    web.invoke_close();
                    slint::quit_event_loop().unwrap();
                }
            }
            step += 1;
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

#[test]
#[ignore = "Needs Chrome and an X11 host with MIT-SHM"]
fn chrome_video_controls_and_native_frames() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("player.html");
    std::fs::write(
        &path,
        r#"<!doctype html>
        <style>body{background:rgb(23,40,50)}video{width:100%;height:100%}
        .ytp-chrome-bottom{position:absolute;bottom:0;width:100%;height:55px;background:red}</style>
        <section><video muted autoplay></video><div class="ytp-chrome-bottom"></div></section>
        <script>
        const canvas = document.createElement('canvas'), ctx = canvas.getContext('2d');
        canvas.width=640; canvas.height=360;
        const bar = document.querySelector('div');
        document.querySelector('video').srcObject=canvas.captureStream(25);
        let frame=0;
        setInterval(()=>{
            ctx.fillStyle='rgb(112,60,130)';ctx.fillRect(0,0,640,360);
            ctx.fillStyle='white';ctx.fillRect(16+frame++%560,225,48,20);
        },40);
        onkeydown = e => {
            if(e.key==='f') document.querySelector('section').requestFullscreen();
            if(e.key==='h') bar.style.opacity=0;
            if(e.key==='ArrowRight') bar.style.opacity=1;
        };
        onpointermove=()=>bar.style.opacity=1;
        </script>"#,
    )
    .unwrap();
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.global::<Ui>().set_chrome_clock(true);
    menu.show().unwrap();
    menu.window().set_maximized(true);
    browser.open_profile(
        &menu,
        &format!("file://{}", path.display()),
        dir.path().join("profile"),
    );
    let done = Rc::new(Cell::new(false));
    let result = done.clone();
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let start = std::time::Instant::now();
    let mut step = 0;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(450),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            if start.elapsed() > Duration::from_secs(16) {
                eprintln!(
                    "player timeout at {step}, hidden={}, native={:?}, size={:?}",
                    web.get_controls_hidden(),
                    chrome_surface_color(&menu),
                    menu.window().size()
                );
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            match step {
                0 if web.get_ready() && start.elapsed() > Duration::from_secs(2) => {
                    eprintln!("Maximized {:?}", menu.window().size());
                    web.invoke_key("f".into(), false, false, false)
                }
                1 if web.get_clock_visible() => web.invoke_key("h".into(), false, false, false),
                2 if web.get_controls_hidden()
                    && web.get_playing()
                    && !web.get_clock_visible()
                    && matches!(chrome_surface_color(&menu), Some(108..=116)) =>
                {
                    eprintln!("Fullscreen {:?}", menu.window().size());
                    web.invoke_pointer(0.35, 0.64, 0, 0.)
                }
                3 if web.get_clock_visible() && chrome_surface_color(&menu).is_none() => {
                    web.invoke_key("h".into(), false, false, false)
                }
                4 if web.get_controls_hidden() => press(&menu, Key::LeftArrow),
                5 if !web.get_clock_visible() => press(&menu, Key::RightArrow),
                6 if web.get_clock_visible() => press(&menu, Key::Escape),
                7 if !web.get_fullscreen() && !web.get_clock_visible() => {
                    eprintln!("Restored {:?}", menu.window().size());
                    done.set(true);
                    web.invoke_close();
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            step += 1;
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

#[test]
#[ignore = "Needs WSLg. Exercise resizing and maximizing a non-16:9 window"]
fn measure_resize() {
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let weak = menu.as_weak();
    let verified = Rc::new(Cell::new(0));
    let checks = verified.clone();
    let timer = slint::Timer::default();
    let mut samples = Vec::new();
    let mut last = std::time::Instant::now();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let menu = weak.unwrap();
            let now = std::time::Instant::now();
            samples.push(now.duration_since(last).as_millis());
            last = now;
            let n = samples.len();
            if matches!(n, 66 | 95) {
                let shot = menu.window().take_snapshot().unwrap();
                let (w, h) = (shot.width() as usize, shot.height() as usize);
                let is_dark = |i: usize| shot.as_slice()[i].r < 100;
                let scale = (w as f32 / 1920.).min(h as f32 / 1080.);
                // Check the actual client area after maximize and restore.
                if (menu.global::<Ui>().get_s() - scale).abs() < 0.001
                    && (0..w).all(|x| is_dark(x) && is_dark((h - 1) * w + x))
                    && (0..h).all(|y| is_dark(y * w) && is_dark(y * w + w - 1))
                {
                    checks.set(checks.get() + 1);
                }
            }
            if n < 51 {
                menu.window()
                    .set_size(LogicalSize::new(980. + n as f32 * 9., 640. + n as f32 * 2.));
            } else if n == 51 {
                let measured = &mut samples[6..];
                measured.sort_unstable();
                eprintln!("resize median {} ms, p95 {} ms", measured[22], measured[42]);
                snapshot(&menu, "resized");
                menu.window().set_maximized(true);
            } else if n == 66 {
                eprintln!("maximized {:?}", menu.window().size());
                snapshot(&menu, "maximized");
                menu.window().set_maximized(false);
            } else if n < 95 && n > 78 {
                menu.window()
                    .set_position(LogicalPosition::new(40. + 10. * (n - 78) as f32, 80.));
            } else if n == 95 {
                eprintln!("moved to {:?}", menu.window().position());
                snapshot(&menu, "restored");
                slint::quit_event_loop().unwrap();
            }
        },
    );
    slint::run_event_loop().unwrap();
    assert_eq!(verified.get(), 2);
}

#[test]
#[ignore = "Needs WSLg and Chrome. Check native resolution and input across a live resize"]
fn chrome_native_resize() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("size.html");
    std::fs::write(&path, r#"<!doctype html>
        <style>body{background:rgb(24,60,90)}button{position:fixed;right:0;bottom:0;width:40px;height:40px}</style>
        <button onclick="document.body.style.background='rgb(130,70,80)'">OK</button>
        <script>window.onresize=()=>document.body.style.background=innerWidth*devicePixelRatio>1800?'rgb(95,40,90)':'rgb(24,60,90)'</script>"#).unwrap();
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.show().unwrap();
    browser.open_profile(
        &menu,
        &format!("file://{}", path.display()),
        dir.path().join("profile"),
    );
    let timer = slint::Timer::default();
    let weak = menu.as_weak();
    let result = Rc::new(Cell::new(false));
    let done = result.clone();
    let start = std::time::Instant::now();
    let mut step = 0;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(450),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            let size = menu.window().size();
            if start.elapsed() > Duration::from_secs(12) {
                eprintln!(
                    "Resize timed out at {step}, window {size:?}, Chrome {:?}",
                    web.get_frame().size()
                );
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            let Some(pixels) = web.get_frame().to_rgba8_premultiplied() else {
                return;
            };
            let w = pixels.width();
            let h = pixels.height();
            if (w, h) != (size.width, size.height) {
                return;
            }
            let red = pixels.as_slice()[((h - 60) * w + 20) as usize].r;
            eprintln!("resize {step}: {w}x{h}, marker {red}");
            match step {
                0 if red == 24 => menu.window().set_size(slint::PhysicalSize::new(1920, 1080)),
                1 if red == 95 && w == 1920 && h == 1080 => menu.window().set_maximized(true),
                2 if red == 95 && w > 1920 && w * 9 != h * 16 => {
                    let shot = menu.window().take_snapshot().unwrap();
                    if ![1, w - 2]
                        .iter()
                        .all(|x| shot.as_slice()[(h / 2 * w + x) as usize].r == 95)
                    {
                        return;
                    }
                    snapshot(&menu, "chrome-native-max");
                    let position = LogicalPosition::new(
                        (w - 18) as f32 / menu.window().scale_factor(),
                        (h - 18) as f32 / menu.window().scale_factor(),
                    );
                    let button = PointerEventButton::Left;
                    menu.window()
                        .dispatch_event(WindowEvent::PointerPressed { position, button });
                    menu.window()
                        .dispatch_event(WindowEvent::PointerReleased { position, button });
                }
                3 if red == 130 => menu.window().set_maximized(false),
                4 if w == 1920 => menu.window().set_size(slint::PhysicalSize::new(960, 540)),
                5 if w == 960 && h == 540 && red == 24 => {
                    done.set(true);
                    web.invoke_close();
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            step += 1;
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

#[test]
#[ignore = "Needs WSLg and Chrome. Home freezes the session and preserves both tabs"]
fn chrome_home_resumes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft.html");
    std::fs::write(
        &path,
        r#"<body style="background:rgb(40,70,90)"><input style="width:400px;height:120px" autofocus>
        <script>let n=80;setInterval(()=>{if(document.querySelector('input').value==='a')
        document.body.style.background='rgb('+(++n)+',70,90)'},100)</script>"#,
    )
    .unwrap();
    let (menu, browser) = build_dashboard(false).unwrap();
    menu.show().unwrap();
    browser.open_profile(
        &menu,
        &format!("file://{}", path.display()),
        dir.path().join("profile"),
    );
    let timer = slint::Timer::default();
    let weak = menu.as_weak();
    let result = Rc::new(Cell::new(false));
    let done = result.clone();
    let start = std::time::Instant::now();
    let mut step = 0;
    let mut marker = 0;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(450),
        move || {
            let menu = weak.unwrap();
            let web = menu.global::<Web>();
            let ui = menu.global::<Ui>();
            if start.elapsed() > Duration::from_secs(16) {
                eprintln!("Home timed out at {step}");
                snapshot(&menu, "home-timeout");
                web.invoke_close();
                slint::quit_event_loop().unwrap();
                return;
            }
            if step == 14
                && !ui.get_chrome_paused()
                && ui.get_page() == Page::Switcher
                && web.get_frame().size().width == 0
            {
                done.set(true);
                slint::quit_event_loop().unwrap();
                return;
            }
            let Some(pixels) = web.get_frame().to_rgba8_premultiplied() else {
                return;
            };
            let r = pixels.as_slice()[650 * 1280 + 20].r;
            match step {
                0 if r == 40 => {
                    web.invoke_pointer(0.1, 0.22, 1, 0.);
                    web.invoke_pointer(0.1, 0.22, -1, 0.);
                    web.invoke_key("a".into(), false, false, false);
                }
                1 if r > 80 => web.invoke_shortcut(5),
                2 if r < 80 => web.invoke_shortcut(3),
                3 if r > 80 => {
                    marker = r;
                    press(&menu, Key::Home);
                }
                4..=7 if ui.get_page() == Page::Home && ui.get_chrome_paused() => {}
                8 => ui.invoke_activate(3),
                9 if ui.get_page() == Page::Browser && r > marker && r - marker < 14 => {
                    web.invoke_shortcut(4)
                }
                10 if r < 80 => web.invoke_shortcut(0),
                11 if ui.get_chrome_paused() => ui.invoke_activate(0),
                12 if ui.get_page() == Page::Switcher => press(&menu, Key::DownArrow),
                13 => press(&menu, Key::Return),
                _ => return,
            }
            step += 1;
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

#[test]
#[ignore = "Render appearance settings and optional clocks under WSLg"]
fn render_preferences() {
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_millis(450), move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        navigation::go(&ui, Page::Home, 3);
        ui.invoke_activate(1);
        ui.invoke_activate(navigation::row(&ui, Section::Language));
        ui.invoke_activate(11);
        ui.invoke_activate(13);
        ui.invoke_activate(15);
        ui.invoke_activate(navigation::row(&ui, Section::Appearance));
        for id in [11, 15, 20] {
            ui.invoke_activate(id);
        }
        ui.invoke_activate(navigation::row(&ui, Section::Apps));
        for id in [10, 11] {
            ui.invoke_activate(id);
        }
        ui.set_section(Section::Appearance);
        ui.set_focus_id(20);
        snapshot(&menu, "appearance-large");
        navigation::go(&ui, Page::Home, 3);
        snapshot(&menu, "home-large");
        for (index, name) in [(0, "home-night"), (2, "home-forest"), (3, "home-plain")] {
            ui.set_wallpaper(index);
            snapshot(&menu, name);
        }
        navigation::go(&ui, Page::Video, 0);
        snapshot(&menu, "clock-video");
        navigation::go(&ui, Page::Photos, 0);
        snapshot(&menu, "clock-photos");
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
    let ui = menu.global::<Ui>();
    assert_eq!(ui.get_text_size(), 2);
    assert!(ui.get_media_clock() && ui.get_chrome_clock());
}

#[test]
fn network_navigation_and_password_cleanup() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    let net = menu.global::<Net>();
    let ui = menu.global::<Ui>();
    net.set_host(false);
    net.set_available(true);
    net.set_devices(ModelRc::from(
        &[RadioItem {
            name: "Test Wi-Fi".into(),
            security: "WPA2".into(),
            ..Default::default()
        }][..],
    ));
    assert_eq!(connectivity::navigate(&menu, 10, 0, -1), 15);
    assert_eq!(connectivity::navigate(&menu, 15, 0, 1), 10);
    assert_eq!(connectivity::navigate(&menu, 10, 1, 0), 12);
    assert_eq!(connectivity::navigate(&menu, 12, 0, 1), 14);
    assert_eq!(connectivity::navigate(&menu, 13, 0, 1), 16);
    ui.set_section(Section::Network);
    connectivity::activate(&menu, 16);
    assert_eq!(ui.get_page(), Page::Connection);
    assert_eq!(ui.get_focus_id(), 0);
    press(&menu, Key::UpArrow);
    assert_eq!(ui.get_focus_id(), 47);
    press(&menu, Key::Return);
    assert!(net.get_reveal());
    press(&menu, Key::UpArrow);
    assert_eq!(ui.get_focus_id(), 46);
    press(&menu, Key::Return);
    assert!(net.get_choosing());
    press(&menu, Key::DownArrow);
    press(&menu, Key::Escape);
    assert_eq!(net.get_security(), 0);
    assert_eq!(ui.get_focus_id(), 46);
    press(&menu, Key::Return);
    press(&menu, Key::DownArrow);
    press(&menu, Key::Return);
    assert_eq!(net.get_security(), 1);
    ui.invoke_activate(1);
    assert_eq!(net.get_progress(), t("net.mismatch"));
    ui.invoke_activate(46);
    ui.invoke_activate(48);
    ui.invoke_activate(23); // uppercase keyboard
    ui.invoke_activate(13);
    assert_eq!(net.get_passphrase(), "Q");
    assert_eq!(net.get_mask(), "•");
    press(&menu, Key::Backspace);
    assert_eq!(net.get_mask(), "");
    ui.invoke_activate(34); // symbols
    ui.invoke_activate(2);
    assert_eq!(net.get_passphrase(), "!");
    press(&menu, Key::Escape);
    assert_eq!(ui.get_page(), Page::Settings);
    assert_eq!(net.get_passphrase(), "");
    assert!(!net.get_reveal());
    net.set_host(true);
    assert_eq!(connectivity::navigate(&menu, 12, 0, 1), 13);
    net.set_host(false);
    assert_eq!(net.get_mask(), "");
    net.set_tab(1);
    net.set_devices(ModelRc::from(
        &[RadioItem {
            name: "Test headphones".into(),
            ..Default::default()
        }][..],
    ));
    connectivity::activate(&menu, 16);
    assert_eq!(ui.get_page(), Page::Connection);
    assert_eq!(ui.get_focus_id(), 0);
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!(net.get_progress(), t("net.pairing"));
    assert_eq!(ui.get_focus_id(), 0);
}

#[test]
#[ignore = "Read the Windows radios and active WSL traffic without changing connections"]
fn network_wsl_adapters() {
    let menu = dashboard(false).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let net = menu.global::<Net>();
    assert!(net.get_host());
    crate::i18n::use_language(1);
    ui.set_language(1);
    clock(&ui);
    ui.set_section(Section::Network);
    ui.set_text_size(2);
    navigation::go(&ui, Page::Settings, 10);
    let timer = slint::Timer::default();
    let weak = menu.as_weak();
    let done = Rc::new(Cell::new(false));
    let result = done.clone();
    let start = std::time::Instant::now();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(400),
        move || {
            let menu = weak.unwrap();
            let net = menu.global::<Net>();
            if start.elapsed() > Duration::from_secs(22) {
                eprintln!("Windows radio or traffic sample unavailable");
                slint::quit_event_loop().unwrap();
                return;
            }
            let values = net.get_values();
            if net.get_busy()
                || net.get_adapter().is_empty()
                || net.get_detail() == t("net.windows_missing")
                || values.row_data(0).unwrap() == "—"
            {
                return;
            }
            let tab = net.get_tab() as usize;
            let missing = net.get_adapter() == t(["net.no_wifi", "net.no_bt", "net.no_lan"][tab]);
            eprintln!(
                "Tab {tab}, adapter={} rows={}",
                !missing,
                net.get_devices().row_count()
            );
            assert_eq!(values.row_data(2).unwrap(), "—");
            assert_eq!(net.get_results().row_count(), 0);
            // Redact addresses, network names and paired devices in test screenshots.
            net.set_values(ModelRc::from(
                &[
                    values.row_data(0).unwrap(),
                    values.row_data(1).unwrap(),
                    values.row_data(2).unwrap(),
                    "eth0  ·  192.0.2.1".into(),
                ][..],
            ));
            let redacted: Vec<_> = net
                .get_devices()
                .iter()
                .enumerate()
                .map(|(i, device)| RadioItem {
                    name: format!("{} {}", ["Wi-Fi", "Bluetooth", "Ethernet"][tab], i + 1).into(),
                    connected: device.connected,
                    detail: if device.connected {
                        t("connected").into()
                    } else {
                        "".into()
                    },
                    ..Default::default()
                })
                .collect();
            net.set_devices(ModelRc::from(redacted.as_slice()));
            if !missing {
                net.set_adapter(["Wi-Fi", "Bluetooth", "Ethernet"][tab].into());
                net.set_detail("".into());
            }
            snapshot(
                &menu,
                ["network-wifi", "network-bluetooth", "network-lan"][tab],
            );
            if tab == 0 {
                navigation::settings(&menu, Section::Bluetooth);
            } else if tab == 1 {
                navigation::settings(&menu, Section::Network);
                menu.global::<Ui>().invoke_activate(12);
            } else {
                done.set(true);
                slint::quit_event_loop().unwrap();
            }
        },
    );
    slint::run_event_loop().unwrap();
    assert!(result.get());
}

#[test]
#[ignore = "Render local Wi-Fi and Bluetooth connection fixtures without touching hardware"]
fn network_connection_preview() {
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_millis(300), move || {
        let menu = weak.unwrap();
        let net = menu.global::<Net>();
        let ui = menu.global::<Ui>();
        ui.set_text_size(2);
        crate::i18n::select(&menu, 1);
        for (tab, name) in [(0, "Wi-Fi"), (1, "Bluetooth")] {
            net.set_tab(tab);
            net.set_devices(ModelRc::from(
                &[RadioItem {
                    name: format!("Example {name}").into(),
                    security: if tab == 0 { "WPA2".into() } else { "".into() },
                    detail: t("net.nearby").into(),
                    ..Default::default()
                }][..],
            ));
            connectivity::activate(&menu, 16);
            if tab == 0 {
                net.set_security(3);
                connectivity::password_text(&menu, "example123");
                snapshot(&menu, "wifi-join");
                ui.invoke_activate(46);
                snapshot(&menu, "wifi-security");
                ui.invoke_activate(46);
                ui.invoke_activate(47);
                menu.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: "q".into() });
                snapshot(&menu, "wifi-verify");
                menu.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: "q".into() });
            } else {
                snapshot(&menu, "bluetooth-pair");
            }
            ui.invoke_activate(1);
            net.set_busy(true);
            snapshot(
                &menu,
                if tab == 0 {
                    "wifi-progress"
                } else {
                    "bluetooth-progress"
                },
            );
            net.set_busy(false);
            ui.invoke_activate(0);
        }
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
    let net = menu.global::<Net>();
    assert!(net.get_mask().is_empty() && net.get_passphrase().is_empty());
}

#[test]
fn keyboard_highlights_follow_input_without_moving_focus() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    let ui = menu.global::<Ui>();
    navigation::new_favorite(&ui, "", "", 0);
    let focus = ui.get_focus_id();
    let down = |text: &str| {
        menu.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() })
    };
    let up = |text: &str| {
        menu.window()
            .dispatch_event(WindowEvent::KeyReleased { text: text.into() })
    };
    down("Q");
    down(" ");
    assert_eq!(ui.get_held().row_data(19), Some(true));
    assert_eq!(ui.get_held().row_data(51), Some(true));
    up("Q");
    assert_eq!(ui.get_held().row_data(19), Some(false));
    up(" ");
    assert_eq!(focus, ui.get_focus_id());
    let net = menu.global::<Net>();
    net.set_selected_device(RadioItem {
        security: "WPA2".into(),
        ..Default::default()
    });
    navigation::go(&ui, Page::Connection, 0);
    down("q");
    assert_eq!(ui.get_held().row_data(13), Some(true));
    assert_eq!(net.get_mask(), "•");
    up("q");
    assert_eq!(ui.get_held().row_data(13), Some(false));
    // The entry of Change password and of the wizard has the same keys
    // eleven focus ids on, up to Space at its end.
    navigation::go(&ui, Page::Settings, 10);
    crate::password::open(&ui);
    down("q");
    down(" ");
    assert_eq!(ui.get_held().row_data(24), Some(true));
    assert_eq!(ui.get_held().row_data(56), Some(true));
    // Let go once the keys are gone, it leaves none lit.
    crate::password::close(&ui);
    up("q");
    assert_eq!(ui.get_held().row_count(), 0);
}

#[test]
#[ignore = "Render scrolling, updates and WSL sleep in an isolated window"]
fn settings_scroll_and_sleep_preview() {
    let menu = dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    crate::i18n::select(&menu, 1);
    let net = menu.global::<Net>();
    net.on_refresh(|| {});
    net.on_sample(|_| {});
    net.set_adapter("Wi-Fi".into());
    net.set_devices(ModelRc::new(slint::VecModel::from(
        (1..=12)
            .map(|i| RadioItem {
                name: format!("Network {i}").into(),
                detail: "WPA2".into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    let device = menu.global::<Device>();
    device.on_refresh(|| {});
    device.set_tasks(ModelRc::new(slint::VecModel::from(
        (1..=15)
            .map(|pid| Task {
                name: format!("App {pid}").into(),
                pid,
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_section(Section::Network);
    navigation::go(&ui, Page::Settings, 13);
    menu.show().unwrap();
    let weak = menu.as_weak();
    let timer = slint::Timer::default();
    let mut step = 0;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(115),
        move || {
            let menu = weak.unwrap();
            let ui = menu.global::<Ui>();
            match step {
                0..=4 | 6..=11 => press(&menu, Key::DownArrow),
                5 => {
                    assert_eq!(ui.get_focus_id(), 19);
                    snapshot(&menu, "network-scroll");
                    ui.set_section(Section::Device);
                    ui.set_focus_id(10);
                }
                12 => {
                    assert_eq!(ui.get_focus_id(), 17);
                    snapshot(&menu, "device-scroll");
                    ui.set_section(Section::Updates);
                    ui.set_focus_id(10);
                }
                13 => {
                    snapshot(&menu, "version");
                    ui.invoke_activity();
                    crate::sleep::set_delay(&ui, 1);
                }
                30 => {
                    assert!(ui.get_asleep());
                    assert!(
                        menu.window()
                            .take_snapshot()
                            .unwrap()
                            .as_slice()
                            .iter()
                            .all(|p| p.r == 0 && p.g == 0 && p.b == 0)
                    );
                    press(&menu, Key::Return);
                    assert!(!ui.get_asleep());
                    assert_eq!(ui.get_update_status(), "updates.source");
                    slint::quit_event_loop().unwrap();
                }
                _ => {}
            }
            step += 1;
        },
    );
    slint::run_event_loop().unwrap();
}

#[test]
#[ignore = "Exercise the phone page on a private loopback port and render the TV code"]
fn pairing_loopback_preview() {
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };
    fn call(ip: &str, host: &str, method: &str, path: &str, pin: &str, cookie: &str) -> String {
        let mut sock = TcpStream::connect(ip).unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        write!(sock,"{method} {path} HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\nX-PC-TV: {pin}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
        let mut data = String::new();
        sock.read_to_string(&mut data).unwrap();
        data
    }
    let menu = dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    crate::i18n::select(&menu, 1);
    ui.set_section(Section::Phones);
    navigation::go(&ui, Page::Settings, 10);
    menu.show().unwrap();
    ui.invoke_activate(10);
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_millis(250), move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        ui.invoke_phone_tick();
        assert_eq!(ui.get_reset_delay(), 20);
        let pin = ui.get_phone_pin().to_string();
        ui.invoke_activate(1);
        assert_eq!(ui.get_phone_pin(), pin.as_str());
        let url = ui.get_phone_url().to_string();
        assert!(url.starts_with("http://127.0.0.1:"));
        let ip = url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let host = ip.clone();
        assert!(call(&ip, "pctv.local", "GET", "/", "", "").contains("403 Forbidden"));
        let page = call(&ip, &host, "GET", "/", "", "");
        assert!(page.contains(t("phone.pin")) && !page.contains("{{"));
        assert!(call(&ip, "example.org", "GET", "/", "", "").contains("403 Forbidden"));
        assert!(call(&ip, &host, "POST", "/key/home", "remote", "").contains("403 Forbidden"));
        assert!(page.contains(t("phone.auto_block")));
        assert!(call(&ip, &host, "POST", "/popups/block", "remote", "").contains("403 Forbidden"));
        assert!(call(&ip, &host, "POST", "/pair", "wrong", "").contains("403 Forbidden"));
        let weak = menu.as_weak();
        slint::Timer::single_shot(Duration::from_millis(400), move || {
            let menu = weak.unwrap();
            snapshot(&menu, "pairing-live");
            let reply = call(&ip, &host, "POST", "/pair", &pin, "");
            let cookie = reply
                .lines()
                .find_map(|s| s.strip_prefix("Set-Cookie: "))
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .to_string();
            assert!(reply.contains("HttpOnly") && reply.contains("SameSite=Strict"));
            assert!(call(&ip, &host, "POST", "/pair", &pin, "").contains("429"));
            assert!(reply.ends_with("ask") && reply.contains("Path=/;"));
            assert!(!reply.contains("; Secure"));
            for (path, expected) in [
                ("/popups/block", "block"),
                ("/status", "block"),
                ("/popups/ask", "ask"),
                ("/status", "ask"),
            ] {
                let response = call(&ip, &host, "POST", path, "remote", &cookie);
                assert!(response.contains("200 OK") && response.ends_with(expected));
            }
            // The TV answers a tap once this thread has handled it.
            let (at, name, session) = (ip.clone(), host.clone(), cookie.clone());
            let key = std::thread::spawn(move || {
                call(&at, &name, "POST", "/key/down", "remote", &session)
            });
            let weak = menu.as_weak();
            slint::Timer::single_shot(Duration::from_millis(300), move || {
                assert!(key.join().unwrap().contains("200 OK"));
                let menu = weak.unwrap();
                let ui = menu.global::<Ui>();
                assert_eq!(ui.get_page(), Page::Settings);
                assert_eq!(ui.get_phones().row_count(), 1);
                assert_eq!(ui.get_focus_id(), 11);
                ui.invoke_activate(11);
                assert!(call(&ip, &host, "POST", "/status", "remote", &cookie).contains("403"));
                assert!(
                    call(&ip, &host, "POST", "/popups/block", "remote", &cookie).contains("403")
                );
                slint::quit_event_loop().unwrap();
            });
        });
    });
    slint::run_event_loop().unwrap();
}

#[test]
fn the_wheel_tells_whether_it_moved_the_focus() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let heard = Rc::new(RefCell::new(Vec::new()));
    let log = heard.clone();
    ui.on_wheeled(move |moved| log.borrow_mut().push(moved));
    ui.set_phones(ModelRc::new(slint::VecModel::from(
        vec![slint::SharedString::from("Phone"); 6],
    )));
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    ui.set_section(Section::Phones);
    navigation::go(&ui, Page::Settings, 11);
    let wheel = |delta_y| {
        menu.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(850., 420.),
            delta_x: 0.,
            delta_y,
        });
    };
    // Six phones, four in sight: the list is at its top, goes down by two and
    // is then at its end.
    for delta_y in [60., -60., -60., -60.] {
        wheel(delta_y);
    }
    assert_eq!(*heard.borrow(), [false, true, true, false]);
    assert_eq!(ui.get_focus_id(), 13);
    // The logo video after waking covers the list.
    ui.set_intro(true);
    wheel(60.);
    assert_eq!((heard.borrow().len(), ui.get_focus_id()), (4, 13));
    menu.hide().unwrap();
}

#[test]
fn settings_mouse_wheel_track_and_drag() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let net = menu.global::<Net>();
    net.on_refresh(|| {});
    net.on_sample(|_| {});
    net.set_devices(ModelRc::new(slint::VecModel::from(vec![
        RadioItem::default(
        );
        12
    ])));
    let device = menu.global::<Device>();
    device.on_refresh(|| {});
    device.set_tasks(ModelRc::new(slint::VecModel::from(vec![
        Task::default();
        12
    ])));
    ui.set_phones(ModelRc::new(slint::VecModel::from(
        vec![slint::SharedString::from("Phone"); 12],
    )));
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    let send = |event| menu.window().dispatch_event(event);
    let button = PointerEventButton::Left;
    for (section, first, top, height, rows) in [
        (Section::Network, 16, 714., 236., 3),
        (Section::Device, 12, 680., 258., 4),
        (Section::Phones, 11, 392., 430., 4),
    ] {
        ui.set_section(section);
        navigation::go(&ui, Page::Settings, first);
        let row = LogicalPosition::new(850., top + 28.);
        let track = LogicalPosition::new(1818., top + height - 5.);
        let wheel = |delta_y| {
            send(WindowEvent::PointerScrolled {
                position: row,
                delta_x: 0.,
                delta_y,
            })
        };
        send(WindowEvent::PointerMoved { position: row });
        wheel(-60.);
        send(WindowEvent::PointerMoved { position: row });
        assert_eq!(
            ui.get_focus_id(),
            first + 1,
            "wheel down in section {section:?}"
        );
        wheel(60.);
        send(WindowEvent::PointerMoved { position: row });
        assert_eq!(ui.get_focus_id(), first, "wheel up in section {section:?}");
        send(WindowEvent::PointerPressed {
            position: track,
            button,
        });
        send(WindowEvent::PointerReleased {
            position: track,
            button,
        });
        assert_eq!(
            ui.get_focus_id(),
            first + 12 - rows,
            "track click in section {section:?}"
        );
        send(WindowEvent::PointerPressed {
            position: track,
            button,
        });
        let end = LogicalPosition::new(1818., top + 3.);
        send(WindowEvent::PointerMoved { position: end });
        send(WindowEvent::PointerReleased {
            position: end,
            button,
        });
        assert_eq!(ui.get_focus_id(), first, "drag in section {section:?}");
        press(&menu, Key::DownArrow);
        assert_eq!(ui.get_focus_id(), first + 1);
    }
    menu.hide().unwrap();
}
