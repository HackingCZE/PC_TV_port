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
    // Steps of 25 % above the normal size, so a file without it keeps that size.
    chrome_size: i32,
    keyboard: i32,
    twelve_hour: bool,
    fps: bool,
    developer: bool,
    // Stored the other way round, so that a file without it means "go round".
    stop_at_row_end: bool,
    // As above: a file without it, as from an older version, means tiles.
    settings_menu: bool,
    // Stored the other way round too: a file without it means "with sound".
    intro_silent: bool,
    // As above.
    clicks_off: bool,
    // Relative to the normal loudness: -1 quiet, 0 normal, +1 loud.
    clicks_loudness: i32,
    // As above.
    updates_by_hand: bool,
    sleep_seconds: Option<i32>,
    // Stored as "done", so that a file without it, as on a fresh installation
    // or one from before the wizard, means "not done yet" and shows it.
    setup_done: bool,
    slide_seconds: Option<i32>,
    shuffle: bool,
    app_hinted: bool,
}

impl Preferences {
    fn from_ui(ui: &Ui) -> Self {
        Self {
            wallpaper: ui.get_wallpaper(),
            accent: ui.get_accent_index(),
            font: ui.get_text_size() - 1,
            media_clock: ui.get_media_clock(),
            chrome_clock: ui.get_chrome_clock(),
            chrome_size: ui.get_chrome_size(),
            keyboard: ui.get_keyboard(),
            twelve_hour: ui.get_format() == 1,
            fps: ui.get_fps_on(),
            developer: ui.get_developer(),
            stop_at_row_end: !ui.get_wrap(),
            settings_menu: !ui.get_tiles(),
            intro_silent: !ui.get_intro_sound(),
            clicks_off: ui.get_clicks() == 0,
            clicks_loudness: match ui.get_clicks() {
                0 => 0,
                level => level - 2,
            },
            updates_by_hand: !ui.get_auto_update(),
            sleep_seconds: (ui.get_seconds() != 900).then(|| ui.get_seconds()),
            setup_done: ui.get_setup_done(),
            slide_seconds: (ui.get_slide_seconds() != 5).then(|| ui.get_slide_seconds()),
            shuffle: ui.get_shuffle(),
            app_hinted: ui.get_app_hinted(),
        }
    }

    fn apply(&self, ui: &Ui) {
        crate::sleep::set_delay(ui, self.sleep_seconds.unwrap_or(900));
        ui.set_wallpaper(self.wallpaper.clamp(0, 3));
        ui.set_accent_index(self.accent.clamp(0, 3));
        ui.set_text_size(self.font.clamp(-1, 1) + 1);
        ui.set_media_clock(self.media_clock);
        ui.set_chrome_clock(self.chrome_clock);
        ui.set_chrome_size(self.chrome_size.clamp(0, 3));
        ui.set_keyboard(self.keyboard.clamp(0, 2));
        ui.set_format(i32::from(self.twelve_hour));
        ui.set_fps_on(self.fps);
        ui.set_developer(self.developer);
        ui.set_wrap(!self.stop_at_row_end);
        ui.set_tiles(!self.settings_menu);
        ui.set_intro_sound(!self.intro_silent);
        ui.set_clicks(if self.clicks_off {
            0
        } else {
            self.clicks_loudness.clamp(-1, 1) + 2
        });
        ui.set_auto_update(!self.updates_by_hand);
        ui.set_setup_done(self.setup_done);
        ui.set_slide_seconds(self.slide_seconds.unwrap_or(5).clamp(1, 3600));
        ui.set_shuffle(self.shuffle);
        ui.set_app_hinted(self.app_hinted);
    }

    fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&file, self)?;
        // The new name can reach the disk before the data. A power cut in
        // between would leave an empty file.
        file.as_file().sync_all()?;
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
    use crate::{Page, Section, dashboard, navigation, time_text};
    use chrono::NaiveTime;
    use slint::Model;

    #[test]
    fn preferences_round_trip_and_layout() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = dashboard(true).unwrap();
        let ui = menu.global::<Ui>();
        assert_eq!(Preferences::from_ui(&ui), Preferences::default());
        let open = |section| navigation::settings(&menu, section);
        open(Section::Text);
        ui.invoke_activate(10);
        assert!(ui.get_text_scale() < 1.);
        ui.invoke_activate(11);
        assert_eq!(ui.get_text_scale(), 1.);
        ui.invoke_activate(12);
        open(Section::Appearance);
        for id in [11, 15] {
            ui.invoke_activate(id);
        }
        open(Section::Apps);
        ui.invoke_activate(10);
        assert_eq!(ui.get_wallpaper(), 1);
        assert_eq!(ui.get_accent_index(), 1);
        assert_eq!(ui.get_text_size(), 2);
        assert!(ui.get_media_clock() && !ui.get_chrome_clock());
        ui.invoke_activate(11);
        ui.invoke_activate(10);
        assert!(ui.get_chrome_clock() && !ui.get_media_clock());
        open(Section::Size);
        ui.invoke_activate(13);
        assert_eq!(ui.get_chrome_size(), 3);
        open(Section::Language);
        let first = 10 + ui.get_languages().row_count() as i32;
        ui.invoke_activate(first + 1);
        open(Section::Time);
        ui.invoke_activate(11);
        assert_eq!(ui.get_time(), "7:42 PM");
        open(Section::Power);
        ui.invoke_activate(14);
        assert_eq!(ui.get_seconds(), 0);
        open(Section::Delay);
        ui.invoke_activate(14);
        assert_eq!(ui.get_seconds(), 1);
        assert_eq!(ui.get_sleep_index(), -1);
        open(Section::Updates);
        ui.invoke_activate(12);
        assert!(!ui.get_auto_update());
        // The preview's slideshow: ten seconds, shuffled.
        navigation::go(&ui, Page::Photos, 0);
        for id in [4, 5] {
            ui.invoke_activate(id);
        }
        ui.set_tiles(false);
        let settings = Preferences::from_ui(&ui);
        assert!(settings.settings_menu);
        assert_eq!((settings.slide_seconds, settings.shuffle), (Some(10), true));
        let dir = tempfile::tempdir().unwrap();
        settings.save(dir.path()).unwrap();
        let loaded: Preferences =
            serde_json::from_slice(&fs::read(dir.path().join("preferences.json")).unwrap())
                .unwrap();
        Preferences::default().apply(&ui);
        assert_eq!((ui.get_chrome_size(), ui.get_tiles()), (0, true));
        navigation::new_favorite(&ui, "", "", 0);
        assert_eq!(ui.get_letters().row_data(15).unwrap(), "z");
        loaded.apply(&ui);
        assert_eq!(Preferences::from_ui(&ui), settings);
        navigation::new_favorite(&ui, "", "", 0);
        assert_eq!(ui.get_letters().row_data(15).unwrap(), "y");
        assert_eq!(ui.get_page(), Page::Favorite);
    }

    #[test]
    fn preferences_menu_sounds_keep_their_loudness() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = dashboard(true).unwrap();
        let ui = menu.global::<Ui>();
        let restart = |ui: &Ui| {
            let saved = serde_json::to_string(&Preferences::from_ui(ui)).unwrap();
            ui.set_clicks(-1);
            serde_json::from_str::<Preferences>(&saved)
                .unwrap()
                .apply(ui);
            ui.get_clicks()
        };
        // OK on the row goes from normal over loud and off to quiet.
        navigation::settings(&menu, Section::Picture);
        let levels = [(); 4].map(|()| {
            ui.invoke_activate(15);
            restart(&ui)
        });
        assert_eq!(levels, [3, 0, 1, 2]);
        // Files from before the loudness.
        for (file, level) in [("{}", 2), (r#"{"clicks_off":true}"#, 0)] {
            serde_json::from_str::<Preferences>(file)
                .unwrap()
                .apply(&ui);
            assert_eq!(ui.get_clicks(), level);
        }
    }

    #[test]
    fn preferences_from_before_the_new_sections_still_count() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = dashboard(true).unwrap();
        let ui = menu.global::<Ui>();
        // Everything that has moved to another section since, each different
        // from what a file without it means.
        let file = r#"{"media_clock":true,"chrome_clock":true,"chrome_size":2,
            "stop_at_row_end":true,"intro_silent":true,"sleep_seconds":1800}"#;
        let old: Preferences = serde_json::from_str(file).unwrap();
        old.apply(&ui);
        assert_eq!(Preferences::from_ui(&ui), old);
        assert!(!ui.get_wrap() && !ui.get_intro_sound());
        // An update from before the two looks of Settings gives tiles.
        assert!(ui.get_tiles());
        assert_eq!((ui.get_chrome_size(), ui.get_seconds()), (2, 1800));
        // The controls in their new places change these same fields back.
        for (section, id) in [
            (Section::Apps, 10),
            (Section::Apps, 11),
            (Section::Size, 10),
            (Section::Look, 15),
            (Section::Picture, 16),
            (Section::Power, 11),
        ] {
            navigation::settings(&menu, section);
            ui.invoke_activate(id);
        }
        assert_eq!(Preferences::from_ui(&ui), Preferences::default());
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
