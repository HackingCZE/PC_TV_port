use std::io;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use tv_core::protocol::Website;
use tv_core::protocol::{App, LaunchResult};

fn command(app: App) -> Command {
    let (binary, args): (&str, &[&str]) = match app {
        App::Chrome => (
            "/usr/bin/google-chrome-stable",
            &["--ozone-platform=wayland"],
        ),
        App::Video => ("/usr/bin/mpv", &["--player-operation-mode=pseudo-gui"]),
        App::Photos => ("/usr/bin/gthumb", &["."]),
        App::Files => ("/usr/bin/thunar", &[]),
    };
    let mut command = Command::new(binary);
    if let Some(home) = std::env::var_os("HOME") {
        command.current_dir(home);
    }
    command.args(args).stdin(Stdio::null());
    command
}

static CHILDREN: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

pub fn status() -> [u8; 4] {
    App::ALL.map(|app| {
        if CHILDREN[app as usize - 1].load(Ordering::Relaxed) != 0 {
            2
        } else {
            u8::from(std::path::Path::new(command(app).get_program()).is_file())
        }
    })
}

pub fn launch(app: App) -> LaunchResult {
    spawn(app, command(app))
}

pub fn open(site: Website) -> LaunchResult {
    let mut chrome = command(App::Chrome);
    chrome.arg(site.address());
    spawn(App::Chrome, chrome)
}

fn spawn(app: App, mut command: Command) -> LaunchResult {
    match command.spawn() {
        Ok(mut child) => {
            let children = &CHILDREN[app as usize - 1];
            children.fetch_add(1, Ordering::Relaxed);
            // Reap the process without blocking other clients or the RAM monitor.
            thread::spawn(move || {
                if let Err(error) = child.wait() {
                    eprintln!("Cannot wait for {app:?}: {error}");
                }
                children.fetch_sub(1, Ordering::Relaxed);
            });
            LaunchResult::Started
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => LaunchResult::Unavailable,
        Err(error) => {
            eprintln!("Cannot launch {app:?}: {error}");
            LaunchResult::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn commands_do_not_depend_on_the_shell_or_search_path() {
        for (app, binary) in [
            (App::Chrome, "google-chrome-stable"),
            (App::Video, "mpv"),
            (App::Photos, "gthumb"),
            (App::Files, "thunar"),
        ] {
            assert_eq!(
                command(app).get_program(),
                Path::new("/usr/bin").join(binary)
            );
        }
    }
}
