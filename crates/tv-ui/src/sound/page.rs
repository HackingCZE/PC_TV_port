//! Settings → Sound and the quick panel: the list of outputs and its focus.
use super::Choice;
use super::outputs::{LAPTOP, OTHER, TV};
use crate::indicators::{Change, send};
use crate::{MenuWindow, Page, Section, SoundOutput, Ui};
use slint::{ComponentHandle, Model, ModelRc};

/// What Settings → Sound and the quick panel show.
#[derive(Clone, PartialEq)]
pub struct View {
    pub rows: Vec<SoundOutput>,
    pub chosen: i32,
    pub playing: i32,
}

/// The kind of the row that follows the picture, after those in `outputs`.
pub const PICTURE_ROW: i32 = 3;

/// Focus ids in Settings → Sound: the outputs, and under them the sounds of
/// the menu and of the logo.
const OUTPUTS: i32 = 13;
pub const CLICKS: i32 = 40;
pub const INTRO: i32 = 41;

impl View {
    pub fn show(self, window: &MenuWindow) {
        let ui = window.global::<Ui>();
        let last = OUTPUTS + self.rows.len() as i32 - 1;
        ui.set_sounds(ModelRc::from(self.rows.as_slice()));
        ui.set_output(self.chosen);
        ui.set_sound_now(self.playing);
        // The row in focus may have gone.
        let here = ui.get_page() == Page::Settings && ui.get_section() == Section::Sound;
        if here && (last + 1..CLICKS).contains(&ui.get_focus_id()) {
            ui.set_focus_id(last);
        }
    }
}

/// The rows before PipeWire has answered. The design preview shows samples.
pub fn attach(window: &MenuWindow) {
    let mut rows = vec![(PICTURE_ROW, "")];
    let demo = window.global::<Ui>().get_demo();
    if demo {
        rows.extend([(TV, "TV-55"), (LAPTOP, ""), (OTHER, "Bluetooth")]);
    }
    let row = |(kind, name): (i32, &str)| SoundOutput {
        kind,
        name: name.into(),
        ..Default::default()
    };
    let view = View {
        rows: rows.into_iter().map(row).collect(),
        chosen: 0,
        playing: demo.into(),
    };
    view.show(window);
}

/// OK on a row of the list.
pub fn choose(ui: &Ui, id: i32) {
    let row = id - OUTPUTS;
    let Some(item) = ui.get_sounds().row_data(row as usize) else {
        return;
    };
    ui.set_output(row);
    if ui.get_demo() {
        return ui.set_sound_now(row.max(1));
    }
    send(Change::Output((item.kind != PICTURE_ROW).then(|| Choice {
        key: item.key.into(),
        kind: item.kind,
        name: item.name.into(),
    })));
}

/// The arrows on the outputs and the two rows under them.
pub fn navigate(ui: &Ui, id: i32, dx: i32, dy: i32) -> i32 {
    let last = OUTPUTS + ui.get_sounds().row_count() as i32 - 1;
    match dy {
        _ if dx != 0 => id,
        1 if id < OUTPUTS => OUTPUTS,
        -1 if id == OUTPUTS => 10,
        -1 if id == CLICKS => last,
        1 if id == last => CLICKS,
        _ => (id + dy).min(INTRO),
    }
}
