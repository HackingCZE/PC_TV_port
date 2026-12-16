use crate::i18n::t;
use crate::{MenuWindow, Page, Ui, status};
use slint::{ComponentHandle, Model, ModelRc, platform::Key};

pub fn go(ui: &Ui, page: Page, id: i32) {
    if matches!(ui.get_page(), Page::Pairing | Page::PhoneEdit)
        && !matches!(page, Page::Pairing | Page::PhoneEdit)
    {
        ui.invoke_cancel_pin();
    }
    ui.set_page(page);
    focus(ui, id);
}

fn focus(ui: &Ui, id: i32) {
    ui.set_focus_id(id);
    if ui.get_page() == Page::Home && id >= 7 {
        ui.set_offset(ui.get_offset().clamp((id - 12).max(0), id - 7));
    }
}

fn settings(ui: &Ui, section: i32) {
    ui.set_section(section);
    go(ui, Page::Settings, 10);
}

pub fn new_favorite(ui: &Ui, address: &str, name: &str, field: i32) {
    ui.set_address(address.into());
    ui.set_name(name.into());
    ui.set_field(field);
    ui.set_swatch(4);
    keyboard(ui, false);
    go(ui, Page::Favorite, field);
}

pub(crate) fn keyboard(ui: &Ui, alt: bool) {
    ui.set_diacritics(alt);
    let chars = if alt {
        "ěščřžýáíéůúťďňóĚŠČŘŽÝÁÍÉÚŮŤĎŇÓ@_?!#,=+%&"
    } else if ui.get_keyboard() == 1 {
        "1234567890qwertyuiopasdfghjkl.zxcvbnm-/:"
    } else {
        "1234567890qwertzuiopasdfghjkl.yxcvbnm-/:"
    };
    let keys: Vec<slint::SharedString> = chars.chars().map(|c| c.to_string().into()).collect();
    ui.set_letters(ModelRc::from(keys.as_slice()));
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
    if text.is_empty() {
        value.pop();
    } else if value.chars().count() < if name { 32 } else { 2048 } {
        value.push_str(text);
    }
    if name {
        ui.set_name(value.into());
        initial(ui)
    } else {
        ui.set_address(value.into())
    }
}

fn favorite(ui: &Ui, id: i32) {
    match id {
        0 | 1 => ui.set_field(id),
        2..=6 => ui.set_swatch(id - 2),
        8 => go(ui, Page::Home, 7 + ui.get_sites().row_count() as i32),
        9..=48 => {
            if let Some(c) = ui.get_letters().row_data((id - 9) as usize) {
                type_text(ui, &c)
            }
        }
        49 => type_text(ui, ""),
        50 => keyboard(ui, !ui.get_diacritics()),
        51 => type_text(ui, " "),
        52 => ui.set_field(1 - ui.get_field()),
        _ => {}
    }
}

fn preview(window: &MenuWindow) {
    window.set_message(t("settings.demo").into());
}

fn volume(window: &MenuWindow, step: i32) {
    let ui = window.global::<Ui>();
    ui.set_volume((ui.get_volume() + step * 5).clamp(0, 100));
    if !ui.get_demo() {
        preview(window)
    }
}

fn power(window: &MenuWindow, index: i32) {
    let ui = window.global::<Ui>();
    if !ui.get_demo() {
        if index == 0 {
            crate::sleep::start(window);
        } else {
            preview(window);
        }
        return;
    }
    if index == 0 {
        go(&ui, Page::Sleep, 0)
    } else {
        go(&ui, Page::Power, if index == 1 { 2 } else { 0 })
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

fn active_app(window: &MenuWindow, index: i32, close: bool) {
    let ui = window.global::<Ui>();
    if !close || !ui.get_demo() {
        if let Some(i) = ui.get_active().row_data(index as usize) {
            app(window, i)
        }
        return;
    }
    let mut states = [1; 4];
    for (row, i) in ui.get_active().iter().enumerate() {
        if index >= 0 && row != index as usize {
            states[i as usize] = 2
        }
    }
    status(&ui, states);
    ui.set_focus_id(if ui.get_page() == Page::Settings {
        6
    } else {
        0
    });
}

fn setting(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    if id < 9 {
        settings(&ui, id);
        return;
    }
    let option = id - 10;
    let languages = ui.get_languages().row_count() as i32;
    match (ui.get_section(), option) {
        (0, 0..=2) => {
            volume(window, if option == 1 { -1 } else { 1 });
            return;
        }
        (0, 3..=5) => ui.set_output(option - 3),
        (1, 0..=4) => {
            crate::sleep::set_delay(&ui, crate::sleep::DELAYS[option as usize]);
        }
        (1, 5..=10) => {
            let delta = [3600, -3600, 60, -60, 1, -1][(option - 5) as usize];
            crate::sleep::set_delay(&ui, ui.get_seconds() + delta);
        }
        (2, 0..=3) => ui.set_wallpaper(option),
        (2, 4..=7) => ui.set_accent_index(option - 4),
        (2, 8..=10) => ui.set_text_size(option - 8),
        (2, 11) => ui.set_media_clock(!ui.get_media_clock()),
        (2, 12) => ui.set_chrome_clock(!ui.get_chrome_clock()),
        (3, 0..) if option < languages => {
            crate::i18n::select(window, option);
            return;
        }
        (3, _) if option < languages + 2 => ui.set_keyboard(option - languages),
        (3, _) => ui.set_format(option - languages - 2),
        (4, 0) if ui.get_demo() => go(&ui, Page::Pairing, 0),
        (4, 0..) if !ui.get_demo() => return ui.invoke_manage_phone(option),
        (5, _) if !ui.get_demo() => return crate::connectivity::activate(window, id),
        (6, _) => {
            crate::device::activate(window, id);
            return;
        }
        (7, 0) if !ui.get_demo() => return crate::updates::check(window),
        (7, 2) => ui.set_auto_update(!ui.get_auto_update()),
        (8, 0..=2) => {
            power(window, option);
            return;
        }
        _ => {
            preview(window);
            return;
        }
    }
    if matches!(ui.get_section(), 1..=3) {
        crate::preferences::changed(window);
    } else if !ui.get_demo() {
        preview(window)
    }
}

pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    let n = ui.get_active().row_count() as i32;
    match ui.get_page() {
        Page::Home => match id {
            0 => go(&ui, Page::Switcher, 0),
            1 => settings(&ui, ui.get_section()),
            2 => go(&ui, Page::Panel, 0),
            3..=6 => app(window, id - 3),
            _ => {}
        },
        Page::Switcher if id < n => active_app(window, id, false),
        Page::Switcher if ui.get_chrome_paused() && id == n => {
            window.global::<crate::Web>().invoke_close()
        }
        Page::Switcher if ui.get_demo() => {
            active_app(window, if id == 2 * n { -1 } else { id - n }, true)
        }
        Page::Favorite => favorite(&ui, id),
        Page::Panel => match id {
            0..=2 => volume(window, if id == 1 { -1 } else { 1 }),
            3..=6 => settings(&ui, [0, 1, 4, 0][(id - 3) as usize]),
            7..=9 => power(window, id - 7),
            _ => {}
        },
        Page::Settings => setting(window, id),
        Page::Connection => crate::connectivity::password_action(window, id),
        Page::Ram if id == 1 => settings(&ui, 6),
        Page::Ram if id == 2 => {
            active_app(window, -1, true);
            go(&ui, Page::Home, 3)
        }
        Page::Power if id == 0 => go(&ui, Page::Sleep, 0),
        Page::Files | Page::List if id == 0 => go(&ui, Page::Files, 0),
        Page::Files | Page::List if id == 1 => go(&ui, Page::List, 1),
        Page::Files | Page::List if id == 2 => go(&ui, Page::Video, 0),
        Page::Files | Page::List => preview(window),
        Page::Video | Page::Photos if id == 0 => ui.set_playing(!ui.get_playing()),
        Page::Photos if id == 1 || id == 2 => {
            ui.set_photo((ui.get_photo() + if id == 1 { 2 } else { 1 }) % 3)
        }
        Page::Pairing if ui.get_demo() => settings(&ui, 4),
        Page::Pairing | Page::PhoneEdit => crate::phone::action(&ui, id),
        Page::Mobile => ui.set_mobile(id.clamp(0, 4)),
        _ => go(&ui, Page::Home, 3),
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
    let section = ui.get_section();
    if id < 9 {
        if dx == 1 {
            return 10;
        }
        let next = (id + dy).clamp(0, 8);
        ui.set_section(next);
        return next;
    }
    if section == 0 && id <= 12 {
        if dy < 0 {
            return section;
        }
        if dx != 0 {
            volume(window, dx)
        }
        return if dy == 1 { 13 } else { 10 };
    }
    if section == 0 && id == 13 && dy < 0 {
        return 10;
    }
    let language_rows: Vec<_>;
    let rows: &[i32] = match section {
        0 => &[3, 1, 1, 1],
        1 => &[5, 6],
        2 => &[4, 4, 3, 1, 1],
        3 => {
            let count = ui.get_languages().row_count() as i32;
            language_rows = (0..count)
                .step_by(3)
                .map(|i| (count - i).min(3))
                .chain([2, 2])
                .collect();
            &language_rows
        }
        4 if ui.get_demo() => &[1, 2, 2, 2],
        4 => {
            return if dx < 0 {
                4
            } else {
                (id + dy).clamp(10, 10 + ui.get_phones().row_count() as i32)
            };
        }
        5 if ui.get_demo() => &[1, 1, 1, 1, 1],
        5 => return crate::connectivity::navigate(window, id, dx, dy),
        6 => return crate::device::navigate(window, id, dx, dy),
        7 if ui.get_demo() => &[2, 1],
        8 => &[3],
        _ => &[1],
    };
    let next = 10 + grid(id - 10, rows, dx, dy);
    if dx < 0 && next == id { section } else { next }
}

fn favorite_move(id: i32, dx: i32, dy: i32) -> i32 {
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
            (7, -1, _) => 1,
            (0, _, 1) => 1,
            (1, _, -1) => 0,
            (1, _, 1) => 9,
            (2..=6, _, 1) => 7,
            (7 | 8, _, -1) => 2,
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
pub fn physical_key(window: &MenuWindow, text: &str, pressed: bool) {
    let ui = window.global::<Ui>();
    if ui.get_page() == Page::PhoneEdit {
        let id = if text == char::from(Key::Backspace).to_string() {
            Some(1)
        } else {
            ui.get_letters()
                .iter()
                .position(|k| k.eq_ignore_ascii_case(text))
                .map(|i| 3 + i)
        };
        if let Some(id) = id {
            set_held(ui, id, pressed);
        }
        return;
    }
    let wifi = ui.get_page() == Page::Connection;
    if (wifi && !window.global::<crate::Net>().get_editable())
        || (!wifi && ui.get_page() != Page::Favorite)
    {
        return;
    }
    let Some(c) = text.chars().next() else { return };
    let id = match c {
        ' ' => {
            if wifi {
                45
            } else {
                51
            }
        }
        c if c == char::from(Key::Backspace) => {
            if wifi {
                12
            } else {
                49
            }
        }
        c if !wifi && c == char::from(Key::Tab) => 52,
        c if wifi && c == char::from(Key::Shift) => 23,
        c if c == char::from(Key::Return) => ui.get_focus_id() as usize,
        _ => {
            let letters = ui.get_letters();
            let index = letters.iter().position(|k| k == text).or_else(|| {
                letters
                    .iter()
                    .position(|k| k.to_lowercase() == text.to_lowercase())
            });
            let Some(i) = index else { return };
            if wifi { 2 + i + i / 10 } else { 9 + i }
        }
    };
    set_held(ui, id, pressed);
}

fn set_held(ui: Ui, id: usize, pressed: bool) {
    if id >= 53 {
        return;
    }
    if ui.get_held().row_count() == 0 {
        if !pressed {
            return;
        }
        ui.set_held(ModelRc::new(slint::VecModel::from(vec![false; 53])));
    }
    ui.get_held().set_row_data(id, pressed);
}

pub fn key(window: &MenuWindow, text: &str) {
    let ui = window.global::<Ui>();
    let id = ui.get_focus_id();
    let page = ui.get_page();
    let Some(c) = text.chars().next() else { return };
    if page == Page::PhoneEdit {
        if c == char::from(Key::Escape) {
            return crate::phone::action(&ui, 0);
        }
        if c == char::from(Key::Backspace) {
            return crate::phone::type_char(&ui, "");
        }
        if c.is_ascii_alphanumeric() || c == '-' {
            return crate::phone::type_char(&ui, text);
        }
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
    if c == char::from(Key::Escape) || c == char::from(Key::Home) {
        if c == char::from(Key::Escape) && page == Page::Pairing {
            settings(&ui, 4)
        } else {
            go(&ui, Page::Home, 3)
        }
        return;
    }
    if ui.get_demo() {
        for (i, p) in [
            Page::Ram,
            Page::Sleep,
            Page::Power,
            Page::Mobile,
            Page::Pairing,
        ]
        .into_iter()
        .enumerate()
        {
            if c == char::from([Key::F5, Key::F6, Key::F7, Key::F8, Key::F9][i]) {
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
            ui.set_field(1 - ui.get_field());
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
            go(&ui, Page::Home, 3);
            return;
        }
        _ => return,
    };
    let n = ui.get_active().row_count().max(1) as i32;
    let next = match page {
        Page::Mobile => {
            ui.set_mobile((ui.get_mobile() + dx + dy).rem_euclid(5));
            (ui.get_mobile() + 1) % 5
        }
        Page::Home => grid(id, &[3, 4, ui.get_sites().row_count() as i32 + 1], dx, dy),
        Page::Panel if id < 3 => {
            if dx != 0 {
                volume(window, dx)
            }
            if dy > 0 { 3 } else { 0 }
        }
        Page::Panel => grid(id, &[3, 1, 1, 1, 1, 3], dx, dy),
        Page::Settings => settings_move(window, id, dx, dy),
        Page::Pairing if !ui.get_demo() => (id + dx).clamp(0, 3),
        Page::PhoneEdit => grid(
            id,
            if ui.get_edit_pin() {
                &[3, 10]
            } else {
                &[3, 10, 10, 10, 7]
            },
            dx,
            dy,
        ),
        Page::Connection => crate::connectivity::move_connection(window, id, dx, dy),
        Page::Favorite => favorite_move(id, dx, dy),
        Page::Switcher if ui.get_demo() => grid(id, &[n, n, 1], dx, dy),
        Page::Switcher if ui.get_chrome_paused() => grid(id, &[n, 1], dx, dy),
        Page::Switcher => grid(id, &[n], dx, dy),
        Page::Ram => grid(id, &[3], dx, dy),
        Page::Power | Page::Photos => grid(id, &[4], dx, dy),
        Page::Files | Page::List => grid(id, &[2, 5], dx, dy),
        Page::Video => grid(id, &[2], dx, dy),
        _ => id,
    };
    focus(&ui, next);
}
