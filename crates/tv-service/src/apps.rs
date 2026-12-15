use std::io;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use tv_core::protocol::Website;
use tv_core::protocol::{App, LaunchResult};

const CHROME: &str = "/usr/bin/google-chrome-stable";

fn command() -> Command {
    let mut command = Command::new(CHROME);
    if let Some(home) = std::env::var_os("HOME") {
        command.current_dir(home);
    }
    command.arg("--ozone-platform=wayland").stdin(Stdio::null());
    command
}

static CHILDREN: AtomicUsize = AtomicUsize::new(0);

pub fn status() -> [u8; 4] {
    let chrome = if CHILDREN.load(Ordering::Relaxed) != 0 {
        2
    } else {
        u8::from(std::path::Path::new(CHROME).is_file())
    };
    // The remaining tiles are built into tv-ui.
    [chrome, 1, 1, 1]
}

pub fn launch(app: App) -> LaunchResult {
    match app {
        App::Chrome => spawn(command()),
        App::Video | App::Photos | App::Files => LaunchResult::Unavailable,
    }
}

pub fn open(site: Website) -> LaunchResult {
    let mut chrome = command();
    chrome.arg(site.address());
    spawn(chrome)
}

fn spawn(mut command: Command) -> LaunchResult {
    match command.spawn() {
        Ok(mut child) => {
            CHILDREN.fetch_add(1, Ordering::Relaxed);
            // Reap the process without blocking other clients or the RAM monitor.
            thread::spawn(move || {
                if let Err(error) = child.wait() {
                    eprintln!("Cannot wait for Chrome: {error}");
                }
                CHILDREN.fetch_sub(1, Ordering::Relaxed);
            });
            LaunchResult::Started
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => LaunchResult::Unavailable,
        Err(error) => {
            eprintln!("Cannot launch Chrome: {error}");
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
        assert_eq!(
            command().get_program(),
            Path::new("/usr/bin/google-chrome-stable")
        );
    }

    #[test]
    fn media_never_spawns_external_windows() {
        for app in [App::Video, App::Photos, App::Files] {
            assert_eq!(launch(app), LaunchResult::Unavailable);
        }
        assert_eq!(&status()[1..], &[1, 1, 1]);
    }
}
