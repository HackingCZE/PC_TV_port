//! The intro: one of the logo videos, picked at random, played over everything
//! at start and after waking. The liquid was rendered beforehand, so the box
//! only plays a video, through the same player as the Video app.
use crate::media::video::{self, Playback, Update};
use crate::{MenuWindow, Ui};
use slint::{ComponentHandle, Image, winit_030::WinitWindowAccessor};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The videos last 3.1 s. A slow start (the whole session starting at once)
/// must not cut off the logo, so this counts from the first frame.
const LONGEST: Duration = Duration::from_secs(5);
/// How long the first frame may take, with the still logo of menu.slint on the
/// screen. A disk of 12 MB/s needed 6 s after a cold start. The menu comes
/// back without any frame too, if the player never starts.
const START: Duration = Duration::from_secs(15);

/// A TV shows nothing for a moment after its mode was set or it woke up, so
/// the video waits that long there. Otherwise its beginning is lost.
const TV_DELAY: Duration = Duration::from_millis(1500);

/// Next to the program, in the installed system, or in the source tree. The
/// 4K videos are named `-4k`; they are taken for a screen taller than 1080.
fn videos(large: bool) -> Vec<PathBuf> {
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
    let (big, small): (Vec<_>, Vec<_>) = files.into_iter().partition(|path| is_4k(path));
    if large && !big.is_empty() || small.is_empty() {
        big
    } else {
        small
    }
}

fn is_4k(path: &std::path::Path) -> bool {
    path.file_stem()
        .is_some_and(|s| s.to_string_lossy().ends_with("-4k"))
}

/// Any of the files. The clock is random enough to choose among five.
fn pick(files: &[PathBuf], nanos: u32) -> Option<&PathBuf> {
    files.get(nanos as usize % files.len().max(1))
}

pub fn attach(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    // The video chosen, its player once that has started, and since when the
    // intro waits for the next of them.
    type Intro = (PathBuf, Option<Playback>, Instant);
    let current: Rc<RefCell<Option<Intro>>> = Rc::default();
    let playing = current.clone();
    let weak = window.as_weak();
    ui.on_intro_start(move || {
        let window = weak.unwrap();
        let ui = window.global::<Ui>();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        // At start the window is not at its final size yet, so the screen
        // decides. Frames are drawn at the video's own size: one drawn at the
        // early window size came out small and was blurred by scaling it up.
        let screen = window
            .window()
            .with_winit_window(|w| w.current_monitor().map(|m| m.size().height))
            .flatten()
            .unwrap_or(1080);
        let files = videos(screen > 1080);
        let Some(path) = pick(&files, nanos).filter(|_| !cfg!(test)) else {
            return;
        };
        *playing.borrow_mut() = Some((path.clone(), None, Instant::now()));
        ui.set_intro_frame(Image::default());
        ui.set_intro(true);
    });
    let weak = window.as_weak();
    ui.on_intro_tick(move || {
        let window = weak.unwrap();
        let ui = window.global::<Ui>();
        let mut current = current.borrow_mut();
        let Some((path, player, since)) = current.as_mut() else {
            return ui.set_intro(false);
        };
        let Some(player) = player else {
            let tv = crate::display::ON_TV.load(std::sync::atomic::Ordering::Relaxed);
            if !tv || since.elapsed() >= TV_DELAY {
                let size = if is_4k(path) {
                    (3840, 2160)
                } else {
                    (1920, 1080)
                };
                let sound = ui.get_intro_sound();
                let volume = if sound { ui.get_volume() } else { 0 };
                *player = Some(video::start(path.clone(), size, volume));
                *since = Instant::now();
            }
            return;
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
        let started = ui.get_intro_frame().size().width > 0;
        if ended || since.elapsed() > if started { LONGEST } else { START } {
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
