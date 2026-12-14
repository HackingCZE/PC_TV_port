use std::io;
use std::process::{Command, Stdio};
use std::thread;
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

pub fn launch(app: App) -> LaunchResult {
    match command(app).spawn() {
        Ok(mut child) => {
            // Reap the process without blocking other clients or the RAM monitor.
            thread::spawn(move || {
                if let Err(error) = child.wait() {
                    eprintln!("Cannot wait for {app:?}: {error}");
                }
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
