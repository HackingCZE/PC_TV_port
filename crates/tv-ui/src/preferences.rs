//! PC TV preferences only. No desktop or host configuration is changed.
use crate::{MenuWindow, Ui, config_dir, i18n::t};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use std::{fs, io, path::Path};

#[derive(Serialize, Deserialize, Debug, PartialEq, Default)]
#[serde(default)]
struct Preferences {
    wallpaper: i32,
    accent: i32,
    // Relative to the original text size: -1 small, 0 normal, +1 large.
    font: i32,
    media_clock: bool,
    chrome_clock: bool,
    keyboard: i32,
    twelve_hour: bool,
    sleep_seconds: Option<i32>,
    host_name: Option<String>,
}

impl Preferences {
    fn from_ui(ui: &Ui) -> Self {
        Self {
            wallpaper: ui.get_wallpaper(),
            accent: ui.get_accent_index(),
            font: ui.get_text_size() - 1,
            media_clock: ui.get_media_clock(),
            chrome_clock: ui.get_chrome_clock(),
            keyboard: ui.get_keyboard(),
            twelve_hour: ui.get_format() == 1,
            host_name: (ui.get_host_name() != "pctv").then(|| ui.get_host_name().to_string()),
            sleep_seconds: (ui.get_seconds() != 900).then(|| ui.get_seconds()),
        }
    }

    fn apply(&self, ui: &Ui) {
        ui.set_host_name(
            self.host_name
                .as_deref()
                .filter(|s| crate::phone::valid_name(s))
                .unwrap_or("pctv")
                .into(),
        );
        crate::sleep::set_delay(ui, self.sleep_seconds.unwrap_or(900));
        ui.set_wallpaper(self.wallpaper.clamp(0, 3));
        ui.set_accent_index(self.accent.clamp(0, 3));
        ui.set_text_size(self.font.clamp(-1, 1) + 1);
        ui.set_media_clock(self.media_clock);
        ui.set_chrome_clock(self.chrome_clock);
        ui.set_keyboard(self.keyboard.clamp(0, 1));
        ui.set_format(i32::from(self.twelve_hour));
    }

    fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&file, self)?;
        file.persist(dir.join("preferences.json"))?;
        Ok(())
    }
}

pub fn load(ui: &Ui) {
    if !ui.get_demo()
        && let Some(dir) = config_dir()
        && let Ok(data) = fs::read(dir.join("preferences.json"))
        && let Ok(settings) = serde_json::from_slice::<Preferences>(&data)
    {
        settings.apply(ui);
    }
}

pub fn changed(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    crate::clock(&ui);
    let ok = ui.get_demo()
        || config_dir().is_some_and(|dir| Preferences::from_ui(&ui).save(&dir).is_ok());
    window.set_message(if ok { "" } else { t("settings.save_error") }.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Page, dashboard, navigation, time_text};
    use chrono::NaiveTime;
    use slint::Model;

    #[test]
    fn preferences_round_trip_and_layout() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = dashboard(true).unwrap();
        let ui = menu.global::<Ui>();
        assert_eq!(Preferences::from_ui(&ui), Preferences::default());
        ui.invoke_activate(1);
        ui.invoke_activate(2);
        ui.invoke_activate(18);
        assert!(ui.get_text_scale() < 1.);
        ui.invoke_activate(19);
        assert_eq!(ui.get_text_scale(), 1.);
        for id in [11, 15, 20, 21] {
            ui.invoke_activate(id);
        }
        assert_eq!(ui.get_wallpaper(), 1);
        assert_eq!(ui.get_accent_index(), 1);
        assert_eq!(ui.get_text_size(), 2);
        assert!(ui.get_media_clock() && !ui.get_chrome_clock());
        ui.invoke_activate(22);
        ui.invoke_activate(21);
        assert!(ui.get_chrome_clock() && !ui.get_media_clock());
        ui.invoke_activate(3);
        let first = 10 + ui.get_languages().row_count() as i32;
        ui.invoke_activate(first + 1);
        ui.invoke_activate(first + 3);
        assert_eq!(ui.get_time(), "7:42 PM");
        ui.invoke_activate(1);
        ui.invoke_activate(14);
        assert_eq!(ui.get_seconds(), 0);
        ui.invoke_activate(19);
        assert_eq!(ui.get_seconds(), 1);
        assert_eq!(ui.get_sleep_index(), -1);
        let settings = Preferences::from_ui(&ui);
        let dir = tempfile::tempdir().unwrap();
        settings.save(dir.path()).unwrap();
        let loaded: Preferences =
            serde_json::from_slice(&fs::read(dir.path().join("preferences.json")).unwrap())
                .unwrap();
        Preferences::default().apply(&ui);
        navigation::new_favorite(&ui, "", "", 0);
        assert_eq!(ui.get_letters().row_data(15).unwrap(), "z");
        loaded.apply(&ui);
        assert_eq!(Preferences::from_ui(&ui), settings);
        navigation::new_favorite(&ui, "", "", 0);
        assert_eq!(ui.get_letters().row_data(15).unwrap(), "y");
        assert_eq!(ui.get_page(), Page::Favorite);
    }

    #[test]
    fn preferences_time_boundaries() {
        assert_eq!(time_text(NaiveTime::MIN, true), "12:00 AM");
        assert_eq!(time_text(NaiveTime::MIN, false), "00:00");
        assert_eq!(
            time_text(NaiveTime::from_hms_opt(12, 5, 0).unwrap(), true),
            "12:05 PM"
        );
    }
}
