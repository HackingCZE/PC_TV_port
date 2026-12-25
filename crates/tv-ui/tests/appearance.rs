//! Exercise the built application with its own X server and preferences directory.
use std::{
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, xtest::ConnectionExt as _},
};

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for<T>(description: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "Timed out waiting for {description}"
        );
        sleep(Duration::from_millis(40));
    }
}

#[test]
#[ignore = "Requires Xvfb and xauth"]
fn wallpaper_survives_restart() {
    // Keep virtual remote-control input entirely off the user's desktop.
    if std::env::var_os("PC_TV_TEST_XVFB").is_none() {
        let status = Command::new("xvfb-run")
            .args(["-a", "-s", "-screen 0 1280x720x24 -nolisten unix"])
            .arg(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "wallpaper_survives_restart"])
            .env("PC_TV_TEST_XVFB", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (conn, screen) = x11rb::connect(None).unwrap();
    let root = conn.setup().roots[screen].root;
    let patch = |window| {
        // A patch of sky between the Settings button and the status icons.
        conn.get_image(ImageFormat::Z_PIXMAP, window, 650, 54, 40, 8, u32::MAX)
            .unwrap()
            .reply()
            .ok()
            .map(|reply| reply.data)
            .filter(|data| data.chunks_exact(4).any(|p| p[0] != 0 && p[1] != 0))
    };
    // The scene scaled to this window replaces the stretched one a moment later.
    let sample = |window| {
        let first = patch(window)?;
        sleep(Duration::from_millis(500));
        patch(window).filter(|again| *again == first)
    };
    let launch = || {
        let app = App(Command::new(env!("CARGO_BIN_EXE_tv-ui"))
            .env_remove("WAYLAND_DISPLAY")
            .env("XDG_CONFIG_HOME", dir.path())
            .env("SLINT_BACKEND", "winit-software")
            .env("PC_TV_SETUP", "0")
            .env("PC_TV_INTRO", "0")
            .spawn()
            .unwrap());
        let (window, sky) = wait_for("the dashboard", || {
            conn.query_tree(root)
                .unwrap()
                .reply()
                .unwrap()
                .children
                .into_iter()
                .find_map(|w| {
                    let info = conn.get_window_attributes(w).unwrap().reply().ok()?;
                    if info.map_state != MapState::VIEWABLE {
                        return None;
                    }
                    sample(w).map(|sky| (w, sky))
                })
        });
        (app, window, sky)
    };
    let (app, window, original) = launch();
    conn.set_input_focus(InputFocus::PARENT, window, 0u32)
        .unwrap();
    // Xvfb's default evdev map. Open Settings, Appearance, then select Sea.
    let (up, left, right, enter, down, escape) = (111, 113, 114, 36, 116, 9);
    let press = |key| {
        for kind in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
            conn.xtest_fake_input(kind, key, 0, root, 0, 0, 0).unwrap();
        }
        conn.flush().unwrap();
    };
    for key in [
        up, right, enter, left, down, down, down, down, down, right, right, enter,
    ] {
        press(key);
    }
    wait_for("saved Sea wallpaper", || {
        let data = std::fs::read(dir.path().join("pc-tv-port/preferences.json")).ok()?;
        let settings: serde_json::Value = serde_json::from_slice(&data).unwrap();
        (settings["wallpaper"] == 1).then_some(())
    });
    let settings = wait_for("Appearance panel", || {
        sample(window).filter(|sky| sky != &original)
    });
    press(escape);
    let sea = wait_for("the new background", || {
        sample(window).filter(|sky| sky != &settings && sky != &original)
    });
    drop(app);
    let (_app, _, restored) = launch();
    assert!(
        restored == sea,
        "the rendered wallpaper changed across restart"
    );
}
