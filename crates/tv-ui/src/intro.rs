//! The intro: one of the logo videos, picked at random, played over everything
//! at start and after waking. The liquid was rendered beforehand, so the box
//! only plays a video, through the same player as the Video app.
use crate::media::video::{self, Playback, Update};
use crate::{MenuWindow, Ui};
use slint::{ComponentHandle, Image};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The videos last 3.1 s. A slow start (the whole session starting at once)
/// must not cut off the logo, so this counts from the first frame; the menu
/// comes back without any frame too, if the player never starts.
const LONGEST: Duration = Duration::from_secs(5);

/// Next to the program, in the installed system, or in the source tree.
fn videos() -> Vec<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("intro")));
    let folders = [
        beside,
        Some("/opt/pctv/intro".into()),
        Some(concat!(env!("CARGO_MANIFEST_DIR"), "/intro").into()),
    ];
    let Some(dir) = folders.into_iter().flatten().find(|dir| dir.is_dir()) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| entries.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    files.retain(|path| path.extension().is_some_and(|ext| ext == "mp4"));
    files.sort();
    files
}

/// Any of the files. The clock is random enough to choose among five.
fn pick(files: &[PathBuf], nanos: u32) -> Option<&PathBuf> {
    files.get(nanos as usize % files.len().max(1))
}

pub fn attach(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    let current: Rc<RefCell<Option<(Playback, Instant)>>> = Rc::default();
    let playing = current.clone();
    let weak = window.as_weak();
    ui.on_intro_start(move || {
        let window = weak.unwrap();
        let ui = window.global::<Ui>();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let files = videos();
        let Some(path) = pick(&files, nanos).filter(|_| !cfg!(test)) else {
            return;
        };
        // Drawn at the window's own size, so the menu never scales the frame:
        // a scaled frame looks blocky. The player scales the 1080p video itself.
        let size = window.window().size();
        let width = (size.width.clamp(640, 3840) / 16) * 16;
        let player = video::start(path.clone(), (width, width * 9 / 16), ui.get_volume());
        *playing.borrow_mut() = Some((player, Instant::now()));
        ui.set_intro_frame(Image::default());
        ui.set_intro(true);
    });
    let weak = window.as_weak();
    ui.on_intro_tick(move || {
        let window = weak.unwrap();
        let ui = window.global::<Ui>();
        let mut current = current.borrow_mut();
        let Some((player, since)) = current.as_mut() else {
            return ui.set_intro(false);
        };
        if let Ok(frame) = player.frames.try_recv() {
            if ui.get_intro_frame().size().width == 0 {
                *since = Instant::now();
            }
            ui.set_intro_frame(Image::from_rgb8(frame));
        }
        let ended = player
            .updates
            .try_iter()
            .any(|u| matches!(u, Update::End | Update::Error(_)));
        if ended || since.elapsed() > LONGEST {
            // Dropping the playback closes its command channel, which ends the player.
            *current = None;
            // The video ends on black; the overlay then fades out over the menu.
            ui.set_intro_frame(Image::default());
            ui.set_intro(false);
        }
    });
}

#[test]
fn any_video_can_be_picked_and_none_is_no_intro() {
    let files: Vec<PathBuf> = (1..=5).map(|i| format!("intro-{i}.mp4").into()).collect();
    let picked: std::collections::HashSet<_> = (0..5).map(|n| pick(&files, n)).collect();
    assert_eq!(picked.len(), 5);
    assert!(pick(&[], 7).is_none());
}
