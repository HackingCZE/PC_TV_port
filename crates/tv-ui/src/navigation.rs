use crate::i18n::t;
use crate::indicators::Change;
use crate::{MenuWindow, Page, Section, SectionItem, Ui};
use slint::{ComponentHandle, Model, ModelRc, platform::Key};

pub fn go(ui: &Ui, page: Page, id: i32) {
    if ui.get_page() == Page::Pairing && page != Page::Pairing {
        ui.invoke_cancel_pin();
    }
    if page != Page::Settings {
        close_views(ui);
    }
    if page != Page::Power {
        ui.set_power_return(-1);
    }
    ui.set_page(page);
    focus(ui, id);
}

fn focus(ui: &Ui, id: i32) {
    if ui.get_locked() {
        crate::signin::keep_focus(id);
    } else {
        ui.set_focus_id(id);
    }
    // Both tile pages show four rows of six and scroll by rows.
    if matches!(ui.get_page(), Page::Sites | Page::Apps) {
        let row = id / 6;
        ui.set_offset(ui.get_offset().clamp((row - 3).max(0), row));
    }
    // Running apps shows four side by side and scrolls by one.
    if ui.get_page() == Page::Switcher {
        let column = id % ui.get_active().row_count().max(1) as i32;
        ui.set_offset(ui.get_offset().clamp((column - 3).max(0), column));
    }
}

/// The views shown in place of a page of Settings.
fn close_views(ui: &Ui) {
    crate::password::close(ui);
    crate::signin::close(ui);
    ui.set_zone_view(false);
}

pub fn attach(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    ui.on_number(|section| section as i32);
    let weak = window.as_weak();
    ui.on_volume_at(move |percent| set_volume(&weak.unwrap(), percent));
    let weak = window.as_weak();
    ui.on_visit(move |section| match section {
        Section::Start => start(&weak.unwrap()),
        _ => settings(&weak.unwrap(), section),
    });
}

/// What `Ui.pages` says about a page of Settings.
fn item(ui: &Ui, section: Section) -> SectionItem {
    let item = ui.get_pages().row_data(section as usize);
    item.unwrap_or_default()
}

/// The place of the section that a page is in among the six, 0 for the start page.
fn place(ui: &Ui, section: Section) -> i32 {
    let top = item(ui, section).path.row_data(0).unwrap_or(section);
    let position = ui.get_sections().iter().position(|other| other == top);
    position.unwrap_or(0) as i32
}

/// The row in the menu at the side for a page, whose focus ids are below zero.
pub fn row(ui: &Ui, section: Section) -> i32 {
    ui.get_section_list() + place(ui, section)
}

/// The section behind a row of the menu.
fn section_at(ui: &Ui, row: i32) -> Section {
    let position = row - ui.get_section_list();
    let section = ui.get_sections().row_data(position as usize);
    section.unwrap_or(Section::Connection)
}

/// Shows a page and returns the focus id of its first control, or of the
/// choice in use where it has them.
fn enter(window: &MenuWindow, section: Section) -> i32 {
    show(window, section);
    let ui = window.global::<Ui>();
    let chosen = match section {
        Section::Display => {
            crate::display::select(window, 10);
            0
        }
        Section::Network | Section::Cable | Section::Bluetooth | Section::Speed => {
            return crate::connectivity::first(window);
        }
        Section::Sound => ui.get_output(),
        Section::Clicks => ui.get_clicks(),
        Section::Appearance => ui.get_wallpaper(),
        Section::Text => ui.get_text_size(),
        Section::Layout => i32::from(!ui.get_tiles()),
        Section::Language => ui.get_language(),
        Section::Time => ui.get_format(),
        Section::Size => ui.get_chrome_size(),
        // A time of one's own has the row after the presets.
        Section::Power if ui.get_sleep_index() < 0 => crate::sleep::DELAYS.len() as i32,
        Section::Power => ui.get_sleep_index(),
        _ => 0,
    };
    10 + chosen
}

fn show(window: &MenuWindow, section: Section) {
    crate::connectivity::enter(window, section);
    window.global::<Ui>().set_section(section);
}

/// The start of Settings: the tiles, on the one last used, or the menu at the
/// side on its section.
pub fn start(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    let place = place(&ui, ui.get_section());
    let list = ui.get_section_list();
    close_views(&ui);
    if ui.get_tiles() {
        show(window, Section::Start);
        go(&ui, Page::Settings, 10 + place);
    } else {
        show(window, section_at(&ui, list + place));
        go(&ui, Page::Settings, list + place);
    }
}

/// Back in Settings: to what opened the page, to the start or out.
fn back(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    let section = ui.get_section();
    let page = item(&ui, section);
    if let Some(above) = page.path.iter().last() {
        enter(window, above);
        go(&ui, Page::Settings, page.id);
    } else if !ui.get_tiles() && on_volume(&ui) {
        // Left, which leads to the menu elsewhere, is taken there.
        ui.set_focus_id(row(&ui, section));
    } else if ui.get_tiles() && section != Section::Start {
        start(window);
    } else {
        go(&ui, Page::Home, 3);
    }
}

pub fn settings(window: &MenuWindow, section: Section) {
    close_views(&window.global::<Ui>());
    let first = enter(window, section);
    go(&window.global::<Ui>(), Page::Settings, first);
}

/// Leave the site form for where it was opened: the home tile, or the given
/// row of "All sites".
pub fn leave_form(ui: &Ui, row: i32) {
    if ui.get_form_return() >= 0 {
        go(ui, Page::Home, ui.get_form_return())
    } else {
        go(ui, Page::Sites, row)
    }
}

pub fn new_favorite(ui: &Ui, address: &str, name: &str, field: i32) {
    ui.set_address(address.into());
    ui.set_name(name.into());
    ui.set_swatch(4);
    ui.set_site_tv(false);
    ui.set_site_ring(true);
    ui.set_site_icon(Default::default());
    ui.set_editing(-1);
    ui.set_form_return(-1);
    select_field(ui, field);
    go(ui, Page::Favorite, field);
}

/// Selects the address (0) or the name (1) and shows the letters it starts with.
fn select_field(ui: &Ui, field: i32) {
    ui.set_field(field);
    if field == 0 {
        crate::keyboard::show_latin(ui);
    } else {
        crate::keyboard::show(ui, 0);
    }
    initial(ui);
}

fn initial(ui: &Ui) {
    ui.set_initial(
        ui.get_name()
            .chars()
            .take(1)
            .collect::<String>()
            .to_uppercase()
            .into(),
    );
}

fn type_text(ui: &Ui, text: &str) {
    let name = ui.get_field() == 1;
    let mut value = if name {
        ui.get_name()
    } else {
        ui.get_address()
    }
    .to_string();
    if text.is_empty() || value.chars().count() < if name { 32 } else { 2048 } {
        crate::entry::edit(ui, &mut value, text);
    }
    if name {
        ui.set_name(value.into());
        initial(ui)
    } else {
        ui.set_address(value.into());
        // An icon fetched for the earlier address no longer belongs here.
        ui.set_site_icon(Default::default());
    }
}

fn favorite(ui: &Ui, id: i32) {
    match id {
        0 | 1 => select_field(ui, id),
        2..=6 => ui.set_swatch(id - 2),
        8 => leave_form(ui, ui.get_sites().row_count() as i32),
        9..=48 => {
            if let Some(c) = ui.get_letters().row_data((id - 9) as usize) {
                type_text(ui, &c)
            }
        }
        49 => type_text(ui, ""),
        50 => crate::keyboard::next(ui),
        51 => type_text(ui, " "),
        52 => select_field(ui, 1 - ui.get_field()),
        53 => ui.set_site_tv(!ui.get_site_tv()),
        54 => ui.set_site_ring(!ui.get_site_ring()),
        _ => {}
    }
}

fn preview(window: &MenuWindow) {
    window.set_message(t("settings.demo").into());
}

pub fn volume(window: &MenuWindow, step: i32) {
    set_volume(window, window.global::<Ui>().get_volume() + step * 5);
}

/// Left and Right on the volume, `dx` already mirrored for right to left. The
/// bar is not mirrored, so Right is louder in both.
pub fn turn(window: &MenuWindow, dx: i32) {
    let rtl = window.global::<Ui>().get_rtl();
    volume(window, if rtl { -dx } else { dx });
}

/// In Settings the volume is in focus, or the mouse is on its − or +.
fn on_volume(ui: &Ui) -> bool {
    ui.get_section() == Section::Picture && (10..=12).contains(&ui.get_focus_id())
}

fn set_volume(window: &MenuWindow, percent: i32) {
    let ui = window.global::<Ui>();
    let volume = percent.clamp(0, 100);
    ui.set_volume(volume);
    crate::indicators::send(Change::Volume(volume));
    if ui.get_silent() {
        mute(window);
    }
}

pub fn mute(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    ui.set_silent(!ui.get_silent());
    crate::indicators::send(Change::Mute(ui.get_silent()));
}

/// The volume's three places: the bar switches the sound off and on.
pub fn sound(window: &MenuWindow, id: i32) {
    match id {
        0 => mute(window),
        1 => volume(window, -1),
        _ => volume(window, 1),
    }
}

pub fn power(window: &MenuWindow, index: i32) {
    let ui = window.global::<Ui>();
    match index {
        0 if ui.get_demo() => go(&ui, Page::Sleep, 0),
        0 => crate::sleep::start(window),
        // Restart and Power off ask first, on Restart or on Sleep instead.
        _ => go(&ui, Page::Power, if index == 1 { 2 } else { 0 }),
    }
}

/// Leaves the page as Home does, for what comes over it by itself: Chrome and
/// a video pause and stay open. Not by the key, which a notice or an update
/// could take.
pub fn leave(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    ui.set_moving(-1);
    match ui.get_page() {
        Page::Browser => window.global::<crate::Web>().invoke_home(),
        Page::Connection => {
            window.global::<crate::Net>().set_choosing(false);
            crate::connectivity::password_action(window, 0);
        }
        _ if crate::media::handles(&ui) => window.global::<crate::Media>().invoke_leave(),
        _ => {}
    }
}

/// The Power question from any page, for the laptop's power button.
pub fn power_question(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    let page = ui.get_page();
    let wizard = page == Page::Setup;
    if page == Page::Power {
        return;
    }
    if !wizard {
        leave(window);
    }
    ui.set_power_return(if wizard { ui.get_focus_id() } else { -1 });
    go(&ui, Page::Power, 0);
}

/// From the Power question to Home, or back to the wizard it was opened over.
fn leave_power(ui: &Ui) {
    let id = ui.get_power_return();
    if id >= 0 {
        go(ui, Page::Setup, id)
    } else {
        go(ui, Page::Home, 3)
    }
}

fn app(window: &MenuWindow, index: i32) {
    let ui = window.global::<Ui>();
    if ui.get_demo() {
        go(
            &ui,
            [Page::Browser, Page::Video, Page::Photos, Page::Files][index as usize],
            0,
        )
    } else {
        window.invoke_launch(index)
    }
}

fn setting(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    if id < 0 {
        return settings(window, section_at(&ui, id));
    }
    if ui.get_sign_in_view() {
        return crate::signin::choose(window, id);
    }
    if ui.get_password_view() {
        return crate::password::activate(window, id);
    }
    if ui.get_zone_view() {
        return crate::timezone::activate(window, id);
    }
    let section = ui.get_section();
    // What opens a page of its own says so in `Ui.pages`.
    let opens = |page: &SectionItem| page.id == id && page.path.iter().last() == Some(section);
    if let Some(page) = ui.get_pages().iter().find(opens)
        && (page.section != Section::Developer || ui.get_developer())
    {
        return settings(window, page.section);
    }
    let option = id - 10;
    let languages = ui.get_languages().row_count() as i32;
    match (section, option) {
        (Section::Start, 0..) => {
            return settings(window, section_at(&ui, ui.get_section_list() + option));
        }
        (Section::Picture, 0..=2) => return sound(window, option),
        (Section::Picture, 6) => ui.set_intro_sound(!ui.get_intro_sound()),
        (Section::Sound, _) => return crate::sound::choose(&ui, id),
        // The OK that chose it is heard in the new loudness, see clicks.rs.
        (Section::Clicks, 0..=3) => ui.set_clicks(option),
        (Section::Look, 5) => ui.set_wrap(!ui.get_wrap()),
        (Section::Appearance, 0..=3) => ui.set_wallpaper(option),
        (Section::Appearance, 4..=7) => ui.set_accent_index(option - 4),
        (Section::Text, 0..=2) => ui.set_text_size(option),
        // Settings starts over in the look chosen.
        (Section::Layout, 0 | 1) => {
            ui.set_tiles(option == 0);
            crate::preferences::changed(window);
            return start(window);
        }
        (Section::Language, 0..) if option < languages => {
            return crate::i18n::select(window, option);
        }
        (Section::Language, _) => ui.set_keyboard(option - languages),
        (Section::Time, 0 | 1) => ui.set_format(option),
        (Section::Time, _) => return crate::timezone::open(&ui),
        (Section::Apps, 0) => ui.set_media_clock(!ui.get_media_clock()),
        (Section::Apps, 1) => ui.set_chrome_clock(!ui.get_chrome_clock()),
        (Section::Size, 0..=3) => ui.set_chrome_size(option),
        (Section::Power, 0..=4) => {
            crate::sleep::set_delay(&ui, crate::sleep::DELAYS[option as usize]);
        }
        (Section::Power, 6..=8) => return power(window, option - 6),
        (Section::Delay, 0..=5) => {
            let delta = [3600, -3600, 60, -60, 1, -1][option as usize];
            crate::sleep::set_delay(&ui, ui.get_seconds() + delta);
        }
        (Section::Phones, 0) if ui.get_demo() => return go(&ui, Page::Pairing, 0),
        (Section::Phones, 0..) => return ui.invoke_manage_phone(option),
        (Section::Network | Section::Cable | Section::Bluetooth | Section::Speed, _)
            if !ui.get_demo() =>
        {
            return crate::connectivity::activate(window, id);
        }
        (Section::System, 3) if !ui.get_demo() => return crate::about::open(window),
        (Section::Tasks, _) => return crate::device::activate(window, id),
        (Section::Updates, 0) if !ui.get_demo() => return crate::updates::activate(window),
        (Section::Updates, 1) if !ui.get_demo() => {
            return crate::updates::debian::activate(window);
        }
        (Section::Updates, 2) => ui.set_auto_update(!ui.get_auto_update()),
        (Section::Security, _) if id == crate::password::ROW => return crate::password::open(&ui),
        (Section::Security, _) if id == crate::signin::ROW => return crate::signin::open(window),
        (Section::Security, 2) if ui.get_developer() => {
            return crate::developer::toggle_ssh(window);
        }
        (Section::Display, _) => return crate::display::activate(window, id),
        (Section::Developer, _) if ui.get_developer() => {
            return crate::developer::activate(window, option);
        }
        // Rows that only the design preview shows, such as its networks.
        _ if ui.get_demo() => return preview(window),
        _ => return,
    }
    // What is left are choices to remember.
    crate::preferences::changed(window);
}

pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    let n = ui.get_active().row_count() as i32;
    match ui.get_page() {
        Page::Home => match id {
            0 => go(&ui, Page::Switcher, 0),
            1 => start(window),
            2 => go(&ui, Page::Panel, 0),
            3..=6 => app(window, id - 3),
            13 if ui.get_extra_apps().row_count() > 0 => go(&ui, Page::Apps, 0),
            _ => {}
        },
        // The apps, a Close under each of them and Close all.
        Page::Switcher if n > 0 && id >= 0 => {
            let row = ui.get_active().row_data((id % n) as usize);
            match (id / n, row) {
                (0, Some(index)) => app(window, index),
                (1, Some(index)) => window.invoke_close_app(index),
                _ => window.invoke_close_app(-1),
            }
        }
        // Cancel, Try again and Force close.
        Page::Force => {
            go(&ui, Page::Switcher, n);
            if id > 0 {
                window.global::<crate::Web>().invoke_force(id == 2);
            }
        }
        Page::Favorite => favorite(&ui, id),
        Page::Panel => crate::panel::activate(window, id),
        Page::Settings => setting(window, id),
        Page::Connection => crate::connectivity::password_action(window, id),
        Page::Power if id == 0 && ui.get_demo() => go(&ui, Page::Sleep, 0),
        // Sleep instead, Shut down, Restart and Cancel.
        Page::Power => {
            leave_power(&ui);
            match id {
                0 => crate::sleep::start(window),
                1 => crate::sleep::request(window, "poweroff", "power.failed"),
                2 => crate::sleep::request(window, "reboot", "power.failed"),
                _ => {}
            }
        }
        // Yes (0) goes Home like the rest, No to Settings → Display.
        Page::Recovery if id == 1 => settings(window, Section::Display),
        Page::Files | Page::List if id == 0 => go(&ui, Page::Files, 0),
        Page::Files | Page::List if id == 1 => go(&ui, Page::List, 1),
        Page::Files | Page::List if id == 2 => go(&ui, Page::Video, 0),
        Page::Files | Page::List => preview(window),
        Page::Video | Page::Photos if id == 0 => ui.set_playing(!ui.get_playing()),
        Page::Photos if id == 1 || id == 2 => {
            ui.set_photo((ui.get_photo() + if id == 1 { 2 } else { 1 }) % 3)
        }
        Page::Photos if id == 4 || id == 5 => crate::media::slides(window, id),
        Page::Pairing if ui.get_demo() => settings(window, Section::Phones),
        Page::Pairing => crate::phone::action(&ui, id),
        Page::About => crate::developer::tap(window, id),
        Page::Apps => crate::apps::activate(window, id),
        Page::Store => crate::apps::store::activate(window, id),
        Page::Setup => crate::setup::activate(window, id),
        Page::Mobile => ui.set_mobile(id.clamp(0, 4)),
        _ => go(&ui, Page::Home, 3),
    }
}

/// `grid`, where left and right go round to the other end of a row once
/// its end is reached, if `wrap` is set.
pub fn ring(id: i32, rows: &[i32], dx: i32, dy: i32, wrap: bool) -> i32 {
    let next = grid(id, rows, dx, dy);
    if !wrap || dx == 0 || next != id {
        return next;
    }
    let mut far = id;
    loop {
        let back = grid(far, rows, -dx, 0);
        if back == far {
            return far;
        }
        far = back;
    }
}

// Rows have different lengths. Vertical movement preserves relative horizontal position.
pub(crate) fn grid(id: i32, rows: &[i32], dx: i32, dy: i32) -> i32 {
    let mut start = 0;
    for (r, &len) in rows.iter().enumerate() {
        if id < start + len {
            let row = (r as i32 + dy).clamp(0, rows.len() as i32 - 1) as usize;
            let col = (id - start + dx).clamp(0, len - 1);
            let scaled =
                (col as f32 * (rows[row] - 1) as f32 / (len - 1).max(1) as f32).round() as i32;
            return rows[..row].iter().sum::<i32>() + scaled;
        }
        start += len;
    }
    0
}

fn settings_move(window: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let ui = window.global::<Ui>();
    if ui.get_password_view() {
        return crate::password::navigate(id, dx, dy);
    }
    if ui.get_sign_in_view() {
        return crate::signin::navigate(id, dx, dy);
    }
    if id < 0 {
        if dx == 1 {
            return enter(window, section_at(&ui, id));
        }
        let first = ui.get_section_list();
        let last = first + ui.get_sections().row_count() as i32 - 1;
        let next = (id + dy).clamp(first, last);
        show(window, section_at(&ui, next));
        return next;
    }
    if dx != 0 && on_volume(&ui) {
        turn(window, dx);
        return 10;
    }
    let next = content_move(window, id, dx, dy);
    // The menu at the side is left of the first column and above the first row,
    // on whatever page.
    if !ui.get_tiles() && (dx < 0 || dy < 0) && next == id {
        return row(&ui, ui.get_section());
    }
    next
}

/// The arrows in the content of a section. Where there is nothing further the
/// focus stays.
fn content_move(window: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let ui = window.global::<Ui>();
    let section = ui.get_section();
    let entries = |count: i32| -> Vec<i32> {
        let across = if ui.get_tiles() { 2 } else { 1 };
        let starts = (0..count).step_by(across as usize);
        starts.map(|i| (count - i).min(across)).collect()
    };
    let rows = match section {
        Section::Start => vec![3, 3],
        Section::Connection => entries(5),
        // The volume, above the entries. Left and Right do not come here.
        Section::Picture if id <= 12 => return if dy > 0 { 13 } else { id },
        Section::Picture => {
            let next = 13 + grid(id - 13, &entries(4), dx, dy);
            return if dy < 0 && next == id { 10 } else { next };
        }
        Section::Look => entries(6),
        Section::Apps => entries(3),
        Section::System => entries(if ui.get_developer() { 5 } else { 4 }),
        // When to sleep on the left, and Sleep, Restart and Shut down on the
        // right, each as high as two of those.
        Section::Power => {
            let row = id - 10;
            return match (row, dx) {
                (..=5, 1) => 16 + row / 2,
                (6.., -1) => 10 + (row - 6) * 2,
                (..=5, _) => (id + dy).clamp(10, 15),
                _ => (id + dy).clamp(16, 18),
            };
        }
        Section::Delay => vec![6],
        Section::Appearance => vec![4, 2, 2],
        Section::Layout => vec![2],
        Section::Language => {
            let count = ui.get_languages().row_count() as i32;
            let layouts = ui.get_layouts().row_count() as i32;
            let lines = |count: i32, across: i32| {
                let starts = (0..count).step_by(across as usize);
                starts.map(move |i| (count - i).min(across))
            };
            lines(count, 3).chain(lines(layouts, 2)).collect()
        }
        Section::Time => vec![2, 1],
        Section::Phones => vec![1; 1 + ui.get_phones().row_count()],
        Section::Sound => vec![1; ui.get_sounds().row_count()],
        Section::Text | Section::Updates => vec![1; 3],
        Section::Size | Section::Clicks => vec![1; 4],
        // Password, Sign in at start and, unlocked, SSH access.
        Section::Security => vec![1; if ui.get_developer() { 3 } else { 2 }],
        Section::Developer => vec![1; 2],
        Section::Device => vec![1],
        Section::Network | Section::Cable | Section::Bluetooth | Section::Speed => {
            return crate::connectivity::navigate(window, id, dx, dy);
        }
        Section::Tasks => return crate::device::navigate(window, id, dx, dy),
        Section::Display => return crate::display::navigate(window, id, dx, dy),
    };
    10 + grid(id - 10, &rows, dx, dy)
}

fn favorite_move(id: i32, dx: i32, dy: i32, editing: bool) -> i32 {
    // Delete (56) is above the colours and only there for a saved site.
    if id == 56 {
        return if dy > 0 {
            2
        } else if dx < 0 {
            0
        } else {
            id
        };
    }
    if editing && (2..=6).contains(&id) && dy < 0 {
        return 56;
    }
    // The two switches sit between the colours and Save. The icon button
    // (55) is left of Save, under the preview.
    if (53..=55).contains(&id) {
        return match (id, dx, dy) {
            (55, -1, _) => 1,
            (55, 1, _) => 7,
            (55, _, -1) => 53,
            (55, _, 1) => 16,
            (_, _, -1) => 2,
            (_, _, 1) => id - 46,
            (53, -1, _) => 1,
            _ => (id + dx).clamp(53, 54),
        };
    }
    if id < 9 {
        return match (id, dx, dy) {
            (0 | 1, 1, _) => {
                if id == 0 {
                    2
                } else {
                    7
                }
            }
            (2, -1, _) => 0,
            (7, -1, _) => 55,
            (0, _, 1) => 1,
            (1, _, -1) => 0,
            (1, _, 1) => 9,
            (2..=6, _, 1) => 53,
            (7 | 8, _, -1) => id + 46,
            (7 | 8, _, 1) => 49,
            (2..=6, _, _) => (id + dx).clamp(2, 6),
            (7 | 8, _, _) => (id + dx).clamp(7, 8),
            _ => id,
        };
    }
    let (row, col) = if id >= 49 {
        (id - 49, 10)
    } else {
        ((id - 9) / 10, (id - 9) % 10)
    };
    if row == 0 && dy < 0 {
        return if col > 6 { 7 } else { 1 };
    }
    let col = (col + dx).clamp(0, 10);
    let row = (row + dy).clamp(0, 3);
    if col == 10 {
        49 + row
    } else {
        9 + row * 10 + col
    }
}

// Highlight the displayed layout without moving the remote selection.
// The keys of the Wi-Fi password screen and of the entry of the wizard and
// Change password (see entry.rs) come in rows of eleven: ten letters, then
// delete, capitals, symbols and space. `first` is the focus id of the first
// letter. The site form's keys are laid out differently.
pub fn physical_key(window: &MenuWindow, text: &str, pressed: bool) {
    let ui = window.global::<Ui>();
    let first = if crate::entry::is_open() {
        Some(crate::entry::KEYS as usize)
    } else if ui.get_page() == Page::Connection && window.global::<crate::Net>().get_editable() {
        Some(2)
    } else if ui.get_page() == Page::Favorite {
        None
    } else {
        // A key let go after its keys went away leaves none lit for the next time.
        if !pressed {
            ui.set_held(ModelRc::default());
        }
        return;
    };
    let Some(c) = text.chars().next() else { return };
    let id = match (c, first) {
        (' ', Some(first)) => first + 43,
        (' ', None) => 51,
        (c, Some(first)) if c == char::from(Key::Backspace) => first + 10,
        (c, None) if c == char::from(Key::Backspace) => 49,
        (c, None) if c == char::from(Key::Tab) => 52,
        (c, Some(first)) if c == char::from(Key::Shift) => first + 21,
        (c, _) if c == char::from(Key::Return) => ui.get_focus_id() as usize,
        _ => {
            let letters = ui.get_letters();
            let index = letters.iter().position(|k| k == text).or_else(|| {
                letters
                    .iter()
                    .position(|k| k.to_lowercase() == text.to_lowercase())
            });
            let Some(i) = index else { return };
            first.map_or(9 + i, |first| first + i + i / 10)
        }
    };
    set_held(ui, id, pressed);
}

fn set_held(ui: Ui, id: usize, pressed: bool) {
    // Up to the entry's Space, the last of all keys.
    const KEYS: usize = crate::entry::LAST as usize + 1;
    if id >= KEYS {
        return;
    }
    if ui.get_held().row_count() == 0 {
        if !pressed {
            return;
        }
        ui.set_held(ModelRc::new(slint::VecModel::from(vec![false; KEYS])));
    }
    ui.get_held().set_row_data(id, pressed);
}

pub fn key(window: &MenuWindow, text: &str) {
    let ui = window.global::<Ui>();
    let id = ui.get_focus_id();
    let page = ui.get_page();
    let Some(c) = text.chars().next() else { return };
    // A site is being given a place on the home screen: only the five places
    // can be reached, OK puts it there and Back gives up.
    if ui.get_moving() >= 0 {
        if page != Page::Home || c == char::from(Key::Escape) || c == char::from(Key::Backspace) {
            ui.set_moving(-1);
        } else if c == char::from(Key::Return) || c == ' ' {
            ui.invoke_activate(id);
        } else if c == char::from(Key::LeftArrow) || c == char::from(Key::RightArrow) {
            let left = c == char::from(Key::LeftArrow);
            let step = if left != ui.get_rtl() { -1 } else { 1 };
            focus(&ui, ring(id - 7, &[5], step, 0, ui.get_wrap()) + 7);
        }
        return;
    }
    if page == Page::Connection {
        if window.global::<crate::Net>().get_choosing() {
            match c {
                c if c == char::from(Key::Escape) || c == char::from(Key::Backspace) => {
                    ui.invoke_activate(46)
                }
                c if c == char::from(Key::Return) || c == ' ' => ui.invoke_activate(id),
                c if c == char::from(Key::UpArrow) => ui.set_focus_id((id - 1).max(48)),
                c if c == char::from(Key::DownArrow) => ui.set_focus_id((id + 1).min(52)),
                _ => {}
            }
            return;
        }
        if c == char::from(Key::Escape) || c == char::from(Key::Home) {
            crate::connectivity::password_action(window, 0);
            if c == char::from(Key::Home) {
                go(&ui, Page::Home, 3);
            }
            return;
        }
        if c == char::from(Key::Backspace) {
            return crate::connectivity::password_text(window, "");
        }
        if !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&c) {
            return crate::connectivity::password_text(window, text);
        }
    }
    if page == Page::Sleep {
        go(&ui, Page::Home, 3);
        return;
    }
    // Back is Cancel.
    if page == Page::Force && (c == char::from(Key::Escape) || c == char::from(Key::Backspace)) {
        return activate(window, 0);
    }
    if page == Page::Panel
        && (c == char::from(Key::Escape) || c == char::from(Key::Backspace))
        && crate::panel::back(&ui)
    {
        return;
    }
    if page == Page::Power
        && [Key::Escape, Key::Backspace, Key::Home]
            .iter()
            .any(|k| c == char::from(*k))
    {
        return leave_power(&ui);
    }
    if page == Page::Settings && ui.get_zone_view() {
        return crate::timezone::key(window, c);
    }
    if page == Page::Store
        && [Key::Escape, Key::Backspace]
            .iter()
            .any(|k| c == char::from(*k))
    {
        return crate::apps::store::back(window);
    }
    // Typing into the fields of the wizard or of Settings' Change password and
    // Sign in at start, Backspace included. Back closes the view.
    let signin = page == Page::Settings && ui.get_sign_in_view();
    let password = signin || page == Page::Settings && ui.get_password_view();
    if (page == Page::Setup || password) && crate::entry::typed(&ui, text) {
        return;
    }
    if password && c == char::from(Key::Escape) {
        crate::password::close(&ui);
        crate::signin::close(&ui);
        return ui.set_focus_id(if signin {
            crate::signin::ROW
        } else {
            crate::password::ROW
        });
    }
    // The wizard is not left for Home: Back goes one step back.
    if page == Page::Setup
        && [Key::Escape, Key::Backspace, Key::Home]
            .iter()
            .any(|k| c == char::from(*k))
    {
        if c != char::from(Key::Home) {
            crate::setup::activate(window, crate::setup::BACK);
        }
        return;
    }
    if page == Page::Settings && (c == char::from(Key::Escape) || c == char::from(Key::Backspace)) {
        return back(window);
    }
    // The two pages that open from one of Settings are left as those are.
    let back = c == char::from(Key::Escape)
        || c == char::from(Key::Backspace) && matches!(page, Page::Pairing | Page::About);
    if back || c == char::from(Key::Home) {
        if back && page == Page::Pairing {
            settings(window, Section::Phones)
        } else if back && page == Page::About {
            go(&ui, Page::Settings, 13)
        } else if c == char::from(Key::Escape) && page == Page::Apps {
            go(&ui, Page::Home, 13)
        } else {
            go(&ui, Page::Home, 3)
        }
        return;
    }
    if ui.get_demo() {
        if c == char::from(Key::F5) {
            return crate::running::preview(window);
        }
        if c == char::from(Key::F10) {
            return crate::apps::preview(window);
        }
        for (i, p) in [Page::Sleep, Page::Power, Page::Mobile, Page::Pairing]
            .into_iter()
            .enumerate()
        {
            if c == char::from([Key::F6, Key::F7, Key::F8, Key::F9][i]) {
                go(&ui, p, 0);
                return;
            }
        }
    }
    if page == Page::Favorite {
        if c == char::from(Key::Backspace) {
            type_text(&ui, "");
            return;
        }
        if c == char::from(Key::Tab) {
            select_field(&ui, 1 - ui.get_field());
            return;
        }
        if !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&c) {
            type_text(&ui, text);
            return;
        }
    }
    let (dx, dy) = match c {
        c if c == char::from(Key::LeftArrow) => (-1, 0),
        c if c == char::from(Key::RightArrow) => (1, 0),
        c if c == char::from(Key::DownArrow) => (0, 1),
        c if c == char::from(Key::UpArrow) => (0, -1),
        c if c == char::from(Key::Return) || c == ' ' => {
            ui.invoke_activate(id);
            return;
        }
        c if c == char::from(Key::Backspace) => {
            go(&ui, Page::Home, if page == Page::Sites { 12 } else { 3 });
            return;
        }
        _ => return,
    };
    // Mirrored menus count columns from the right. Keep media controls physical.
    let mirrored = !matches!(
        page,
        Page::Mobile | Page::Video | Page::Photos | Page::Browser
    );
    let dx = if ui.get_rtl() && mirrored { -dx } else { dx };
    let n = ui.get_active().row_count().max(1) as i32;
    let wrap = ui.get_wrap();
    let next = match page {
        Page::Mobile => {
            ui.set_mobile((ui.get_mobile() + dx + dy).rem_euclid(5));
            (ui.get_mobile() + 1) % 5
        }
        Page::Home if ui.get_extra_apps().row_count() > 0 => {
            // Put My apps between Settings and the clock without shifting site IDs.
            let order = [0, 1, 13, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
            let current = order.iter().position(|&i| i == id).unwrap_or(0);
            order[ring(current as i32, &[4, 4, 6], dx, dy, wrap) as usize]
        }
        Page::Home => ring(id, &[3, 4, 6], dx, dy, wrap),
        Page::Apps | Page::Sites => {
            let count = if page == Page::Apps {
                ui.get_extra_apps().row_count() as i32
            } else {
                ui.get_sites().row_count() as i32 + 1
            };
            let rows: Vec<i32> = (0..count)
                .step_by(6)
                .map(|row| (count - row).min(6))
                .collect();
            ring(id, &rows, dx, dy, wrap)
        }
        Page::Store => {
            // The tiles, or the buttons of the question over them.
            let buttons = crate::apps::store::BUTTONS;
            let first = if id < buttons { 0 } else { buttons };
            first + ring(id - first, &crate::apps::store::rows(window), dx, dy, wrap)
        }
        Page::Panel => crate::panel::navigate(window, id, dx, dy),
        Page::Settings => settings_move(window, id, dx, dy),
        Page::Pairing if !ui.get_demo() && ui.get_phone_url().is_empty() => 0,
        Page::Pairing if !ui.get_demo() => (id + dx).clamp(0, 1),
        Page::Connection => crate::connectivity::move_connection(window, id, dx, dy),
        Page::Setup => crate::setup::navigate(&ui, id, dx, dy),
        Page::About => (id + dy).clamp(0, (ui.get_about().row_count() as i32 - 1).max(0)),
        Page::Favorite => favorite_move(id, dx, dy, ui.get_editing() >= 0),
        Page::Switcher if ui.get_active().row_count() > 0 => ring(id, &[n, n, 1], dx, dy, wrap),
        Page::Power => ring(id, &[4], dx, dy, wrap),
        // Without real photos Left and Right only move between the buttons.
        Page::Photos => crate::media::photo_button(id, dx),
        Page::Files | Page::List => ring(id, &[2, 5], dx, dy, wrap),
        Page::Force => ring(id, &[3], dx, dy, wrap),
        Page::Video | Page::Recovery => ring(id, &[2], dx, dy, wrap),
        _ => id,
    };
    focus(&ui, next);
}
