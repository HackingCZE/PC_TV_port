use crate::{Site, Ui};
use serde::{Deserialize, Serialize};
use slint::{Color, Model, ModelRc};
use std::path::PathBuf;
use tv_core::protocol::Website;

#[derive(Clone, Serialize, Deserialize)]
pub struct Bookmark {
    name: String,
    url: String,
    color: usize,
}

pub fn defaults() -> Vec<Bookmark> {
    [
        ("YouTube", "https://www.youtube.com/"),
        ("ČT iVysílání", "https://www.ceskatelevize.cz/ivysilani/"),
        ("Seznam Zprávy", "https://www.seznamzpravy.cz/"),
        ("Počasí", "https://www.pocasi.cz/"),
        ("Recepty", "https://www.recepty.cz/"),
    ]
    .into_iter()
    .enumerate()
    .map(|(color, (name, url))| Bookmark {
        name: name.into(),
        url: url.into(),
        color,
    })
    .collect()
}

fn path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|p| p.join("pc-tv-port/sites.json"))
}

pub fn load() -> std::io::Result<Vec<Bookmark>> {
    let Some(file) = path() else {
        return Ok(defaults());
    };
    match std::fs::read(file) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(defaults()),
        Err(e) => Err(e),
    }
}

pub fn show(ui: &Ui, sites: &[Bookmark]) {
    let tiles: Vec<_> = sites
        .iter()
        .map(|site| Site {
            name: site.name.as_str().into(),
            initials: if site.name == "ČT iVysílání" {
                "iV".into()
            } else {
                site.name
                    .chars()
                    .take(1)
                    .collect::<String>()
                    .to_uppercase()
                    .into()
            },
            tint: ui
                .get_colors()
                .row_data(site.color)
                .unwrap_or(Color::from_rgb_u8(91, 107, 28)),
        })
        .collect();
    ui.set_sites(ModelRc::from(tiles.as_slice()));
}

impl Bookmark {
    pub fn website(&self) -> Option<Website> {
        Website::parse(&self.url)
    }
}

pub fn add(ui: &Ui, sites: &mut Vec<Bookmark>) -> Result<(), &'static str> {
    let raw = ui.get_address();
    let raw = raw.trim();
    let url = if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    };
    let address = Website::parse(&url).ok_or("Zadejte platnou adresu webu.")?;
    let name = ui.get_name();
    let name = name.trim();
    if name.is_empty() {
        return Err("Vyplňte název dlaždice.");
    }
    let mut next = sites.clone();
    next.push(Bookmark {
        name: name.into(),
        url: address.address().into(),
        color: ui.get_swatch() as usize,
    });
    if !ui.get_demo() {
        let file = path().ok_or("Chybí složka pro nastavení.")?;
        let temp = file.with_extension("tmp");
        let save = || -> std::io::Result<()> {
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(&temp, serde_json::to_vec_pretty(&next)?)?;
            std::fs::rename(temp, file)
        };
        save().map_err(|_| "Stránku se nepodařilo uložit.")?;
    }
    *sites = next;
    show(ui, sites);
    Ok(())
}
