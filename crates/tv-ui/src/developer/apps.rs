use crate::{MenuWindow, Page, Ui, config_dir, navigation, t};
use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::os::unix::process::CommandExt;
use std::{
    cell::RefCell, collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::PathBuf,
    process::Command,
};

type Apps = BTreeMap<String, PathBuf>;

fn read() -> Result<(PathBuf, Apps), &'static str> {
    let path = config_dir()
        .ok_or("Missing configuration directory")?
        .join("apps.json");
    let apps = match fs::read(&path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|_| "Invalid apps.json")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Apps::new(),
        Err(_) => return Err("Cannot read apps.json"),
    };
    Ok((path, apps))
}

fn show(ui: &Ui, apps: &Apps) {
    let titles: Vec<SharedString> = apps.keys().map(|name| name.as_str().into()).collect();
    ui.set_extra_apps(ModelRc::from(titles.as_slice()));
    if ui.get_page() == Page::Apps {
        if titles.is_empty() {
            navigation::go(ui, Page::Home, 3);
        } else {
            navigation::go(
                ui,
                Page::Apps,
                ui.get_focus_id().min(titles.len() as i32 - 1),
            );
        }
    } else if titles.is_empty() && ui.get_page() == Page::Home && ui.get_focus_id() == 13 {
        ui.set_focus_id(3);
    }
}

pub fn load(ui: &Ui) {
    if let Ok((_, apps)) = read() {
        show(ui, &apps);
    }
}

fn executable(path: &std::path::Path) -> bool {
    path.is_absolute()
        && path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub fn change(ui: &Ui, args: &[&str]) -> Result<(), &'static str> {
    let (path, mut apps) = read()?;
    match *args {
        ["add", name, program] if super::title(name) => {
            let program = PathBuf::from(program);
            if !executable(&program) {
                return Err("Expected an absolute path to an executable");
            }
            apps.insert(name.to_owned(), program);
        }
        ["remove", name] => {
            apps.remove(name).ok_or("No such app")?;
        }
        _ => return Err("Expected app add NAME /absolute/path or app remove NAME"),
    }
    let save = || -> std::io::Result<()> {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&file, &apps)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    };
    save().map_err(|_| "Cannot save apps.json")?;
    show(ui, &apps);
    Ok(())
}

pub fn launch(menu: &MenuWindow, index: i32) {
    let ui = menu.global::<Ui>();
    let Some(name) = ui.get_extra_apps().row_data(index as usize) else {
        return;
    };
    let program = read()
        .ok()
        .and_then(|(_, mut apps)| apps.remove(name.as_str()));
    if !program.is_some_and(|p| executable(&p) && run(menu, Command::new(p))) {
        menu.set_message(t("dev.failed").into());
    }
}

thread_local! {
    static RUNNING: RefCell<Vec<Pid>> = const { RefCell::new(Vec::new()) };
}

/// Asks the running programs to end, each with what it has started itself.
pub fn close() {
    RUNNING.with_borrow_mut(|running| {
        running.retain(|pid| kill_process_group(*pid, Signal::TERM).is_ok());
    });
}

/// A program has ended. What it left running, as a script that starts an app
/// in the background does, is still closed by `close`.
fn ended(pid: Pid) {
    RUNNING.with_borrow_mut(|running| {
        running.retain(|p| *p != pid || test_kill_process_group(pid).is_ok());
    });
}

/// Starts a program and counts it as running, which keeps the laptop awake,
/// until it ends.
// ponytail: a program that leaves its window to another process and ends, as
// gnome-terminal does, stops counting too early.
fn run(menu: &MenuWindow, mut command: Command) -> bool {
    let Ok(mut child) = command.process_group(0).spawn() else {
        return false;
    };
    let pid = Pid::from_child(&child);
    RUNNING.with_borrow_mut(|running| running.push(pid));
    let ui = menu.global::<Ui>();
    ui.set_extra_running(ui.get_extra_running() + 1);
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        let _ = child.wait();
        let _ = weak.upgrade_in_event_loop(move |menu| {
            ended(pid);
            let ui = menu.global::<Ui>();
            ui.set_extra_running(ui.get_extra_running() - 1);
        });
    });
    true
}

#[test]
fn a_running_app_keeps_the_laptop_awake() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    assert!(!run(&menu, Command::new("/nonexistent")));
    assert!(!crate::sleep::blocked(&menu));
    assert!(run(&menu, Command::new("true")));
    assert!(crate::sleep::blocked(&menu));
}

#[test]
fn an_app_that_a_script_left_running_is_closed_too() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let gone = |pid: Pid| {
        (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            !std::path::Path::new(&format!("/proc/{}", pid.as_raw_nonzero())).exists()
        })
    };
    let mut script = Command::new("sh");
    script.args(["-c", "sleep 60 &"]);
    assert!(run(&menu, script));
    let pid = RUNNING.with_borrow(|running| running[0]);
    assert!(gone(pid));
    ended(pid);
    assert_eq!(RUNNING.with_borrow(|running| running.len()), 1);
    close();
    assert!((0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        ended(pid);
        RUNNING.with_borrow(|running| running.is_empty())
    }));
}
