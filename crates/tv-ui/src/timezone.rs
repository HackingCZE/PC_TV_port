//! Settings → Language → Time zone: a list of regions, then of their cities.
//! The wizard's step (setup/zone.rs) shows the same list and can search it.
//! The system keeps the choice. image/system.sh lets the TV user change it.
use crate::{MenuWindow, Ui, i18n::t};
use slint::{ComponentHandle, Model, ModelRc, SharedString, platform::Key};
use std::{collections::BTreeSet, fs, path::Path, process::Command, thread};

const ZONES: &str = "/usr/share/zoneinfo";
/// The first row of the list, as everywhere in Settings.
const FIRST: i32 = 10;

/// The zones in use somewhere from zone.tab, such as `Europe/Prague`.
fn zones(table: &str) -> BTreeSet<&str> {
    let rows = table.lines().filter(|line| !line.starts_with('#'));
    rows.filter_map(|line| line.split('\t').nth(2)).collect()
}

/// The rows of the list: the regions, or the cities of `region`.
fn rows(table: &str, region: &str) -> Vec<String> {
    let split = zones(table)
        .into_iter()
        .filter_map(|zone| zone.split_once('/'));
    if region.is_empty() {
        let regions: BTreeSet<_> = split.map(|(region, _)| region.to_owned()).collect();
        return regions.into_iter().collect();
    }
    let cities = split.filter(|(of, _)| *of == region);
    cities.map(|(_, city)| city.to_owned()).collect()
}

/// The zones with every word of `text` in their name. Only letters and digits
/// count, so "new york" finds `America/New_York`. Without any nothing is found.
fn matching(table: &str, text: &str) -> Vec<String> {
    // The slash stays: "per" is not in `Europe/Rome`.
    let plain = |name: &str| -> String {
        let letters = name.chars().filter(|c| c.is_alphanumeric() || *c == '/');
        letters.flat_map(char::to_lowercase).collect()
    };
    let words: Vec<String> = text.split_whitespace().map(plain).collect();
    if !text.contains(char::is_alphanumeric) {
        return Vec::new();
    }
    let found = zones(table).into_iter().filter(|zone| {
        let zone = plain(zone);
        words.iter().all(|word| zone.contains(word))
    });
    found.map(str::to_owned).collect()
}

fn table() -> String {
    fs::read_to_string(Path::new(ZONES).join("zone.tab")).unwrap_or_default()
}

fn current() -> String {
    let link = fs::read_link("/etc/localtime").unwrap_or_default();
    let name = link.to_string_lossy();
    // The link is relative on some systems.
    name.split_once("zoneinfo/")
        .map_or_else(String::new, |(_, zone)| zone.to_owned())
}

pub fn attach(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    if !ui.get_demo() {
        ui.set_zone(current().into());
    }
}

fn fill(ui: &Ui, region: &str, rows: &[String]) {
    let rows: Vec<SharedString> = rows.iter().map(|row| row.as_str().into()).collect();
    ui.set_zone_region(region.into());
    ui.set_zone_rows(ModelRc::from(rows.as_slice()));
}

/// Fills the list with the regions, or with the cities of one.
pub fn list(ui: &Ui, region: &str) {
    fill(ui, region, &rows(&table(), region));
}

/// Fills the list with the zones that `text` finds. Without any it stays as
/// it is and this returns false.
pub fn find(ui: &Ui, text: &str) -> bool {
    let found = matching(&table(), text);
    if !found.is_empty() {
        fill(ui, "", &found);
    }
    !found.is_empty()
}

/// What `row` of the list stands for: a whole zone, or a region alone.
pub fn name(ui: &Ui, row: i32) -> Option<String> {
    let name = ui.get_zone_rows().row_data(row.try_into().ok()?)?;
    let region = ui.get_zone_region();
    Some(match region.is_empty() {
        true => name.into(),
        false => format!("{region}/{name}"),
    })
}

/// The row of the zone in use or of its region, otherwise the first one.
pub fn chosen(ui: &Ui) -> i32 {
    let zone = ui.get_zone();
    let region = zone.split_once('/').map(|(region, _)| region);
    let used = |name: String| name == zone.as_str() || Some(name.as_str()) == region;
    let count = ui.get_zone_rows().row_count() as i32;
    let mut rows = 0..count;
    rows.find(|&row| name(ui, row).is_some_and(used))
        .unwrap_or(0)
}

/// Shows the regions, or the cities of one, with the one in use focused.
fn show(ui: &Ui, region: &str) {
    list(ui, region);
    ui.set_zone_view(true);
    ui.set_focus_id(FIRST + chosen(ui));
}

pub fn open(ui: &Ui) {
    show(ui, "");
}

/// Where Language's own row for the zone is: after its other choices.
pub fn row(ui: &Ui) -> i32 {
    FIRST + (ui.get_languages().row_count() + ui.get_layouts().row_count()) as i32 + 2
}

fn close(ui: &Ui) {
    ui.set_zone_view(false);
    ui.set_focus_id(row(ui));
}

pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    // A click on a section leaves the list.
    if id < FIRST {
        ui.set_zone_view(false);
        ui.set_section(id);
        return ui.set_focus_id(id);
    }
    let Some(name) = name(&ui, id - FIRST) else {
        return;
    };
    if ui.get_zone_region().is_empty() {
        return show(&ui, &name);
    }
    close(&ui);
    set(window, name);
}

/// Changes the system's zone on a thread. The clock follows, or a message
/// says that it failed. The preview only shows the choice.
pub fn set(window: &MenuWindow, zone: String) {
    let ui = window.global::<Ui>();
    if ui.get_demo() || cfg!(test) {
        return ui.set_zone(zone.into());
    }
    let weak = window.as_weak();
    let failed = t("zone.error");
    thread::spawn(move || {
        let done = Command::new("timedatectl")
            .args(["--no-ask-password", "set-timezone", &zone])
            .status();
        let done = done.is_ok_and(|status| status.success());
        let _ = weak.upgrade_in_event_loop(move |window| {
            let ui = window.global::<Ui>();
            ui.set_zone(current().into());
            crate::clock(&ui);
            if !done {
                window.set_message(failed.into());
            }
        });
    });
}

pub fn key(window: &MenuWindow, key: char) {
    let ui = window.global::<Ui>();
    let id = ui.get_focus_id();
    let last = FIRST + ui.get_zone_rows().row_count() as i32 - 1;
    let is = |k: Key| key == char::from(k);
    if is(Key::UpArrow) {
        ui.set_focus_id((id - 1).max(FIRST));
    } else if is(Key::DownArrow) {
        ui.set_focus_id((id + 1).min(last));
    } else if is(Key::Return) || key == ' ' {
        ui.invoke_activate(id);
    } else if is(Key::Home) {
        crate::navigation::go(&ui, crate::Page::Home, 3);
    } else if is(Key::Escape) || is(Key::Backspace) {
        if ui.get_zone_region().is_empty() {
            close(&ui);
        } else {
            show(&ui, "");
        }
    }
}

#[test]
fn zones_are_listed_by_region_and_city() {
    let table = "# codes\nCZ\t+5005+01426\tEurope/Prague\nGB\t+513030-0000731\tEurope/London\n\
        US\t+394606-0860929\tAmerica/Indiana/Indianapolis\tEastern\n";
    assert_eq!(rows(table, ""), ["America", "Europe"]);
    assert_eq!(rows(table, "Europe"), ["London", "Prague"]);
    assert_eq!(rows(table, "America"), ["Indiana/Indianapolis"]);
}

#[test]
fn a_search_ignores_case_and_what_joins_the_words() {
    let table = "US\t+404251-0740023\tAmerica/New_York\tEastern\nCZ\t+5005+01426\tEurope/Prague\n\
        GB\t+513030-0000731\tEurope/London\n";
    assert_eq!(matching(table, "new york"), ["America/New_York"]);
    assert_eq!(matching(table, " PRAG"), ["Europe/Prague"]);
    // A region finds all its cities.
    assert_eq!(
        matching(table, "europe"),
        ["Europe/London", "Europe/Prague"]
    );
    assert_eq!(matching(table, "America New-York"), ["America/New_York"]);
    // Letters on both sides of the slash are not one word, and nothing typed
    // or a sign alone does not find every zone.
    for text in ["praha", "pep", "", " ", "-", "/"] {
        assert!(matching(table, text).is_empty(), "{text}");
    }
}

#[test]
fn back_leaves_the_zones_one_level_at_a_time() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(true).unwrap();
    let ui = menu.global::<Ui>();
    use crate::Section;
    ui.set_page(crate::Page::Settings);
    ui.set_section(Section::Language);
    ui.set_zone("Europe/Prague".into());
    ui.invoke_activate(row(&ui));
    assert!(ui.get_zone_view());
    show(&ui, "Europe");
    let press = |k: Key| ui.invoke_key(SharedString::from(char::from(k)));
    press(Key::Escape);
    assert!(ui.get_zone_view() && ui.get_zone_region().is_empty());
    press(Key::Escape);
    assert!(!ui.get_zone_view());
    assert_eq!(ui.get_focus_id(), row(&ui));
    // A click on another section closes them, or they would take its keys.
    ui.invoke_activate(row(&ui));
    assert!(ui.get_zone_view());
    ui.invoke_activate(Section::Sound);
    assert!(!ui.get_zone_view() && ui.get_section() == Section::Sound);
}
