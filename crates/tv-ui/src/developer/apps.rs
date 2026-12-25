//! The programs of `pctv app add`, kept in apps.json.
use crate::{Ui, config_dir};
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::PathBuf};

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

pub fn load(ui: &Ui) {
    if let Ok((_, apps)) = read() {
        crate::apps::set_programs(ui, apps.into_keys().collect());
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
    crate::apps::set_programs(ui, apps.into_keys().collect());
    Ok(())
}

/// The program behind a tile of My apps.
pub fn program(name: &str) -> Option<PathBuf> {
    let program = read().ok()?.1.remove(name)?;
    executable(&program).then_some(program)
}
