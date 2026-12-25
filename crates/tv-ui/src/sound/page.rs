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

/// The focus id of the first output.
const OUTPUTS: i32 = 10;

impl View {
    pub fn show(self, window: &MenuWindow) {
        let ui = window.global::<Ui>();
        let last = OUTPUTS + self.rows.len() as i32 - 1;
        ui.set_sounds(ModelRc::from(self.rows.as_slice()));
        ui.set_output(self.chosen);
        ui.set_sound_now(self.playing);
        // The row in focus may have gone.
        let here = ui.get_page() == Page::Settings && ui.get_section() == Section::Sound;
        if here && ui.get_focus_id() > last {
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
