//! The masked text entry of the wizard and of Settings' Change password:
//! one to three fields, typed into from the physical keyboard as on the site
//! form, or from the keys on the screen as on the Wi-Fi password screen. A
//! view shows a `SecretField` for each field, slot 0 to 2 with the focus ids
//! `FIELD` to `FIELD + 2`, and `EntryKeys` with the focus ids `KEYS` to
//! `LAST`. It calls `open` when it is shown, passes its focus ids to
//! `navigate` and gets the typed text from `take`. A search has one field that
//! shows what is typed, see `open_search`.
use crate::{Ui, navigation};
use slint::{Model, ModelRc, SharedString, platform::Key};
use std::cell::RefCell;

pub const FIELD: i32 = 10;
pub const KEYS: i32 = 13;
// Four rows of eleven: ten letters, then delete, capitals, symbols, space.
pub const LAST: i32 = KEYS + 43;

#[derive(Default)]
struct Entry {
    // What the fields hold. The page shows only bullets.
    typed: [String; 3],
    // How many fields are shown, 0 while the entry is closed.
    fields: i32,
    // The keys shown, see `connectivity::key_set`.
    keys: i32,
    // The text itself is shown instead of bullets.
    plain: bool,
}

thread_local! {
    static ENTRY: RefCell<Entry> = Default::default();
}

fn show(ui: &Ui, typed: &[String; 3], plain: bool) {
    let masks: Vec<SharedString> = typed
        .iter()
        .map(|value| match plain {
            true => value.as_str().into(),
            false => "•".repeat(value.chars().count()).into(),
        })
        .collect();
    ui.set_masks(ModelRc::from(masks.as_slice()));
}

/// Shows `fields` empty fields, the first one selected, and letters on the
/// keys. With 0 the entry is closed and takes no typing.
pub fn open(ui: &Ui, fields: i32) {
    start(ui, fields, false);
}

/// Shows one empty field for a search. `Ui.masks` holds what is typed.
pub fn open_search(ui: &Ui) {
    start(ui, 1, true);
}

fn start(ui: &Ui, fields: i32, plain: bool) {
    ui.set_caret_tail(0);
    ui.set_editor_id(ui.get_editor_id() + 1);
    let old = ENTRY.replace(Entry {
        fields,
        plain,
        typed: empty(),
        ..Default::default()
    });
    old.typed.into_iter().for_each(wipe);
    show(ui, &Default::default(), plain);
    ui.set_field(FIELD);
    crate::connectivity::key_set(ui, 0);
}

/// Whether fields and keys are shown.
pub fn is_open() -> bool {
    ENTRY.with_borrow(|entry| entry.fields > 0)
}

/// Room for all that `type_text` takes, so that growing leaves no copies.
fn empty() -> [String; 3] {
    std::array::from_fn(|_| String::with_capacity(64))
}

/// Overwrites a typed password that is no longer needed, and what was deleted
/// from its end.
pub fn wipe(text: String) {
    let mut bytes = text.into_bytes();
    bytes.clear();
    bytes.resize(bytes.capacity(), 0);
    std::hint::black_box(&bytes);
}

/// Empties the fields and returns what they held.
pub fn take(ui: &Ui) -> [String; 3] {
    show(ui, &Default::default(), false);
    ENTRY.with_borrow_mut(|entry| std::mem::replace(&mut entry.typed, empty()))
}

fn insertion(value: &str, tail: i32) -> usize {
    if tail <= 0 {
        return value.len();
    }
    value.char_indices().rev().nth(tail as usize - 1).map_or(0, |(i, _)| i)
}

pub fn with_caret(text: SharedString, tail: i32) -> SharedString {
    let mut value = text.to_string();
    value.insert(insertion(&value, tail), '│');
    value.into()
}

/// All input sources use the same insertion point. Empty text is Backspace.
pub fn edit(ui: &Ui, value: &mut String, text: &str) {
    let at = insertion(value, ui.get_caret_tail());
    if text.is_empty() {
        if let Some((start, _)) = value[..at].char_indices().next_back() {
            value.replace_range(start..at, "");
        }
    } else {
        value.insert_str(at, text);
    }
}

pub fn length(ui: &Ui) -> usize {
    ENTRY.with_borrow(|entry| {
        entry.typed[(ui.get_field() - FIELD).clamp(0, 2) as usize].chars().count()
    })
}

fn type_text(ui: &Ui, text: &str) {
    ENTRY.with_borrow_mut(|entry| {
        let value = &mut entry.typed[(ui.get_field() - FIELD).clamp(0, 2) as usize];
        if value.len() + text.len() <= 64 {
            edit(ui, value, text);
        }
        show(ui, &entry.typed, entry.plain);
    });
}

/// A key of the physical keyboard: Backspace deletes, Tab moves to the next
/// field and a character is typed. Returns whether the entry took it.
pub fn typed(ui: &Ui, text: &str) -> bool {
    let fields = ENTRY.with_borrow(|entry| entry.fields);
    match text.chars().next() {
        _ if fields == 0 => return false,
        Some(c) if c == char::from(Key::Backspace) => type_text(ui, ""),
        Some(c) if c == char::from(Key::Tab) => {
            ui.set_field(FIELD + (ui.get_field() - FIELD + 1).rem_euclid(fields))
        }
        Some(c) if !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&c) => {
            type_text(ui, text)
        }
        _ => return false,
    }
    true
}

/// OK on a field selects it, on a key types it. Returns whether `id` belongs
/// to the entry.
pub fn activate(ui: &Ui, id: i32) -> bool {
    let fields = ENTRY.with_borrow(|entry| entry.fields);
    if (FIELD..FIELD + fields).contains(&id) {
        ui.set_field(id);
    } else if fields > 0 && (KEYS..=LAST).contains(&id) {
        press(ui, id - KEYS);
    } else {
        return false;
    }
    true
}

/// A key on the screen, counted from the first letter.
fn press(ui: &Ui, key: i32) {
    match (key / 11, key % 11) {
        (0, 10) => type_text(ui, ""),
        (1, 10) if ui.get_keyboard() == 2 => {
            ENTRY.with_borrow_mut(|entry| entry.keys = 0);
            crate::keyboard::next(ui);
        }
        (row @ (1 | 2), 10) => {
            let keys = ENTRY.with_borrow_mut(|entry| {
                entry.keys = if entry.keys == row { 0 } else { row };
                entry.keys
            });
            crate::connectivity::key_set(ui, keys);
        }
        (3, 10) => type_text(ui, " "),
        (row, column) => {
            if let Some(c) = ui.get_letters().row_data((row * 10 + column) as usize) {
                type_text(ui, &c)
            }
        }
    }
}

/// Moves among `top`, the focus ids of the row above the keys, the four rows
/// of keys and `bottom`, the row under them.
pub fn navigate(id: i32, dx: i32, dy: i32, top: &[i32], bottom: &[i32]) -> i32 {
    let ids: Vec<i32> = top
        .iter()
        .copied()
        .chain(KEYS..=LAST)
        .chain(bottom.iter().copied())
        .collect();
    let index = ids.iter().position(|&i| i == id).unwrap_or(ids.len() - 1);
    let rows = [top.len() as i32, 11, 11, 11, 11, bottom.len() as i32];
    ids[navigation::grid(index as i32, &rows, dx, dy) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_between_the_row_above_the_keys_and_the_buttons() {
        let go = |id, dx, dy| navigate(id, dx, dy, &[FIELD, FIELD + 1, 12], &[2, 3, 4]);
        // Up from the last button to Space, the end of the last row of keys,
        // and from the first key to the first field.
        assert_eq!((go(4, 0, -1), go(KEYS, 0, -1)), (LAST, FIELD));
        // Down from the button above the keys to Delete, and from the first
        // letter of the last row to the first button.
        assert_eq!((go(12, 0, 1), go(KEYS + 33, 0, 1)), (KEYS + 10, 2));
        assert_eq!(go(FIELD, 1, 0), FIELD + 1);
    }
}
