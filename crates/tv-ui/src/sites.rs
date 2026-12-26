use crate::i18n::t;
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
    /// Open in the Chrome that says it is a television.
    #[serde(default)]
    pub tv: bool,
    /// Draw the orange focus ring on this site.
    #[serde(default = "yes")]
    pub ring: bool,
    /// The place on the home screen, 0 to 4. The other sites are reached
    /// through "All sites".
    #[serde(default)]
    pub slot: Option<usize>,
}

/// Places for sites on the home screen.
pub const SLOTS: usize = 5;

fn yes() -> bool {
    true
}

/// The sites of the preview and of a new installation. The fifth place on the
/// home screen stays free.
pub fn defaults() -> Vec<Bookmark> {
    [
        // YouTube's interface for televisions. The plain site stays
        // reachable in Chrome. The other services have no such page on the web.
        ("YouTube", "https://www.youtube.com/tv", true),
        ("Netflix", "https://www.netflix.com/", false),
        ("Disney+", "https://www.disneyplus.com/", false),
        ("HBO Max", "https://www.hbomax.com/", false),
    ]
    .into_iter()
    .enumerate()
    .map(|(color, (name, url, tv))| Bookmark {
        name: name.into(),
        url: url.into(),
        color,
        tv,
        // The television interface marks its own selection.
        ring: !tv,
        slot: Some(color),
    })
    .collect()
}

fn path() -> Option<PathBuf> {
    crate::config_dir().map(|dir| dir.join("sites.json"))
}

pub fn load() -> std::io::Result<Vec<Bookmark>> {
    let Some(file) = path() else {
        return Ok(defaults());
    };
    match std::fs::read(file) {
        Ok(data) => {
            let mut sites: Vec<Bookmark> = serde_json::from_slice(&data)?;
            // A file from before the places existed: the first sites get them.
            if sites.iter().all(|site| site.slot.is_none()) {
                for (slot, site) in sites.iter_mut().take(SLOTS).enumerate() {
                    site.slot = Some(slot);
                }
            }
            Ok(sites)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(defaults()),
        Err(e) => Err(e),
    }
}

pub fn show(ui: &Ui, sites: &[Bookmark]) {
    *crate::chrome::RING_OFF.lock().unwrap() = sites
        .iter()
        .filter(|site| !site.ring)
        .filter_map(|site| Some(site.website()?.address().to_owned()))
        .collect();
    let tile = |site: &Bookmark| Site {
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
            icon: site
                .website()
                .and_then(|site| crate::icons::load(&site))
                .unwrap_or_default(),
    };
    let tiles: Vec<_> = sites.iter().map(&tile).collect();
    ui.set_sites(ModelRc::from(tiles.as_slice()));
    // A free place is a tile without a name.
    let home: Vec<_> = (0..SLOTS)
        .map(|slot| at(sites, slot).map(|row| tile(&sites[row])).unwrap_or_default())
        .collect();
    ui.set_home(ModelRc::from(home.as_slice()));
}

/// Fetch the icons not tried yet in the background and show each as it arrives.
// The tests would start wget and reach for the network.
#[cfg_attr(test, allow(unused_variables))]
pub fn fetch_icons(window: &crate::MenuWindow, sites: &[Bookmark]) {
    #[cfg(not(test))]
    {
        let missing: Vec<_> = sites
            .iter()
            .enumerate()
            .filter_map(|(row, site)| Some((row, site.website()?)))
            .filter(|(_, site)| !crate::icons::tried(site))
            .collect();
        if missing.is_empty() {
            return;
        }
        let weak = slint::ComponentHandle::as_weak(window);
        std::thread::spawn(move || {
            for (row, site) in missing {
                if crate::icons::fetch(&site).is_none() {
                    continue;
                }
                // Favorites are only ever added at the end, so the row still fits.
                let _ = weak.upgrade_in_event_loop(move |window| {
                    let ui = slint::ComponentHandle::global::<Ui>(&window);
                    let (tiles, home) = (ui.get_sites(), ui.get_home());
                    if let (Some(mut tile), Some(icon)) =
                        (tiles.row_data(row), crate::icons::load(&site))
                    {
                        tile.icon = icon;
                        // The same site may sit in a place on the home screen.
                        if let Some(place) = home.iter().position(|shown| shown.name == tile.name) {
                            home.set_row_data(place, tile.clone());
                        }
                        tiles.set_row_data(row, tile);
                    }
                });
            }
        });
    }
}

/// The row of the site in a place on the home screen.
pub fn at(sites: &[Bookmark], slot: usize) -> Option<usize> {
    sites.iter().position(|site| site.slot == Some(slot))
}

impl Bookmark {
    pub fn website(&self) -> Option<Website> {
        Website::parse(&self.url)
    }
}

/// The address in the form, with https assumed where none is typed.
fn typed(ui: &Ui) -> Option<Website> {
    let raw = ui.get_address();
    let raw = raw.trim();
    if raw.contains("://") {
        Website::parse(raw)
    } else {
        Website::parse(&format!("https://{raw}"))
    }
}

/// An address typed without http or https, such as `example.org` or
/// `192.168.1.20:8096`. Find out in the background which of the two the site
/// answers on, write the full address into the form and save again. https
/// wins, and it stays the guess when nothing answers. Returns false when the
/// address already says which.
pub fn complete_address(window: &crate::MenuWindow) -> bool {
    use slint::ComponentHandle;
    let ui = window.global::<Ui>();
    let raw = ui.get_address().trim().to_owned();
    if raw.is_empty() || raw.contains("://") {
        return false;
    }
    window.set_message(t("site.check").into());
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let answers = |scheme: &str| {
            Website::parse(&format!("{scheme}://{raw}")).is_some_and(|site| crate::icons::answers(&site))
        };
        let scheme = if !answers("https") && answers("http") { "http" } else { "https" };
        let _ = weak.upgrade_in_event_loop(move |window| {
            let ui = window.global::<Ui>();
            // The form may have been left or changed while this ran.
            if ui.get_page() == crate::Page::Favorite && ui.get_address().trim() == raw {
                window.set_message("".into());
                ui.set_address(format!("{scheme}://{raw}").into());
                ui.invoke_activate(7);
            }
        });
    });
    true
}

/// The form's icon button: fetch the icon of the typed address and show it on
/// the preview tile. Without one the tile keeps its colour and letter.
pub fn preview_icon(window: &crate::MenuWindow) {
    use slint::ComponentHandle;
    let Some(site) = typed(&window.global::<Ui>()) else {
        return window.set_message(t("site.enter").into());
    };
    window.set_message(t("site.icon.wait").into());
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let found = crate::icons::fetch(&site).is_some();
        let _ = weak.upgrade_in_event_loop(move |window| {
            match crate::icons::load(&site).filter(|_| found) {
                Some(icon) => {
                    window.global::<Ui>().set_site_icon(icon);
                    window.set_message("".into());
                }
                None => window.set_message(t("site.icon.none").into()),
            }
        });
    });
}

pub fn command(ui: &Ui, sites: &mut Vec<Bookmark>, args: &[&str]) -> Result<(), &'static str> {
    let mut next = sites.clone();
    match *args {
        ["add", name, url] if crate::developer::title(name) => {
            let address = Website::parse(url).ok_or("Expected an HTTP or HTTPS URL")?;
            if next.iter().any(|site| site.name == name) {
                return Err("Name already in use");
            }
            next.push(Bookmark {
                name: name.into(),
                url: address.address().into(),
                color: sites.len() % 5,
                tv: false,
                ring: true,
                slot: (0..SLOTS).find(|slot| at(sites, *slot).is_none()),
            });
        }
        ["remove", name] => {
            let i = next
                .iter()
                .position(|site| site.name == name)
                .ok_or("No such favorite")?;
            next.remove(i);
        }
        _ => return Err("Expected favorite add NAME URL or favorite remove NAME"),
    }
    store(ui, sites, next)
}

pub fn add(ui: &Ui, sites: &mut Vec<Bookmark>) -> Result<(), &'static str> {
    let address = typed(ui).ok_or(t("site.enter"))?;
    let name = ui.get_name();
    let name = name.trim();
    if name.is_empty() {
        return Err(t("site.required"));
    }
    let mut next = sites.clone();
    let site = Bookmark {
        name: name.into(),
        url: address.address().into(),
        color: ui.get_swatch() as usize,
        tv: ui.get_site_tv(),
        ring: ui.get_site_ring(),
        // A new site takes the first free place on the home screen, if any.
        slot: (0..SLOTS).find(|slot| !sites.iter().any(|site| site.slot == Some(*slot))),
    };
    // An edited site keeps its row and its place.
    match next.get_mut(ui.get_editing() as usize) {
        Some(old) if ui.get_editing() >= 0 => *old = Bookmark { slot: old.slot, ..site },
        _ => next.push(site),
    }
    store(ui, sites, next)
}

/// The wizard's choice: the default sites, or none with every place free.
pub fn chosen(empty: bool) -> Vec<Bookmark> {
    if empty { Vec::new() } else { defaults() }
}

/// Write the changed list, then show it. A failed write changes nothing.
pub fn store(ui: &Ui, sites: &mut Vec<Bookmark>, next: Vec<Bookmark>) -> Result<(), &'static str> {
    if !ui.get_demo() {
        let file = path().ok_or(t("site.config"))?;
        let temp = file.with_extension("tmp");
        let save = || -> std::io::Result<()> {
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(&temp, serde_json::to_vec_pretty(&next)?)?;
            std::fs::File::open(&temp)?.sync_all()?;
            std::fs::rename(temp, file)
        };
        save().map_err(|_| t("site.error"))?;
    }
    *sites = next;
    show(ui, sites);
    Ok(())
}

/// Put the site of a row into a place on the home screen. A site already
/// there takes the mover's old place, or leaves the home screen.
pub fn place(ui: &Ui, sites: &mut Vec<Bookmark>, row: usize, slot: usize) -> Result<(), &'static str> {
    let mut next = sites.clone();
    let Some(old) = next.get(row).map(|site| site.slot) else {
        return Ok(());
    };
    if let Some(other) = at(&next, slot) {
        next[other].slot = old;
    }
    next[row].slot = Some(slot);
    store(ui, sites, next)
}

/// Delete the site in the form. Its place on the home screen becomes free.
pub fn remove(ui: &Ui, sites: &mut Vec<Bookmark>) -> Result<(), &'static str> {
    let mut next = sites.clone();
    if (ui.get_editing() as usize) < next.len() && ui.get_editing() >= 0 {
        next.remove(ui.get_editing() as usize);
    }
    store(ui, sites, next)
}

/// Open the form filled with a saved site.
pub fn edit(ui: &Ui, sites: &[Bookmark], row: usize) {
    let Some(site) = sites.get(row) else { return };
    crate::navigation::new_favorite(ui, &site.url, &site.name, 1);
    ui.set_swatch(site.color as i32);
    ui.set_site_tv(site.tv);
    ui.set_site_ring(site.ring);
    ui.set_site_icon(
        site.website()
            .and_then(|site| crate::icons::load(&site))
            .unwrap_or_default(),
    );
    ui.set_editing(row as i32);
}

#[test]
fn the_wizard_offers_four_sites_and_a_free_place_or_none() {
    let names: Vec<_> = chosen(false).into_iter().map(|site| site.name).collect();
    assert_eq!(names, ["YouTube", "Netflix", "Disney+", "HBO Max"]);
    assert_eq!((at(&chosen(false), 3), at(&chosen(false), 4)), (Some(3), None));
    assert!(chosen(true).is_empty());
}
