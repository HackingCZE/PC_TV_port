mod files;
mod manage;
mod positions;
mod transfer;
pub(crate) mod usb;
pub(crate) mod video;

use crate::i18n::t;
use crate::{FileItem, Media, MenuWindow, Page, Ui, navigation::go};
use files::{Entry, Kind};
use manage::{Job, PASTE, Question};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel, platform::Key};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use std::{cell::RefCell, rc::Rc, thread};
#[cfg(test)]
pub use video::STATS;
use video::{Control, Frame, Playback, Update};

const PAGE_SIZE: usize = 8;
const FIRST_FILE: i32 = 20;

enum Load {
    /// With the folder they are in, or the id of the text why not.
    Directory(Result<(PathBuf, Vec<Entry>), &'static str>),
    Photo(Result<Frame, String>),
    Thumbnail(usize, Frame),
}

#[derive(Default)]
struct Location {
    path: PathBuf,
    place: i32,
    index: usize,
}

/// A video paused where the user left it, with its last picture and times.
struct Film {
    playback: Playback,
    frame: Image,
    position: f32,
    length: f32,
    /// `Session.playing` and `Session.position`.
    playing: Option<(PathBuf, u64)>,
    reached: Option<(f64, f64)>,
}

/// Video, Photos or Files left open with Home.
struct Kept {
    page: Page,
    list: bool,
    location: Location,
    history: Vec<Location>,
    entries: Vec<Entry>,
    film: Option<Film>,
}

pub struct Session {
    places: Vec<(String, PathBuf)>,
    location: Location,
    history: Vec<Location>,
    entries: Vec<Entry>,
    list: bool,
    /// The app on the screen: Video 1, Photos 2 or Files 3.
    app: usize,
    kept: [Option<Kept>; 3],
    pending: Option<Receiver<Load>>,
    playback: Option<Playback>,
    last_input: Instant,
    last_photo: Instant,
    /// The photos in the order of a shuffled slideshow.
    order: Vec<usize>,
    /// The video in the player with its size, and the position and length
    /// last heard of.
    playing: Option<(PathBuf, u64)>,
    position: Option<(f64, f64)>,
    /// The picked files by their place in `entries`.
    picked: BTreeSet<usize>,
    /// What Paste brings, and whether it was cut.
    clipboard: (Vec<PathBuf>, bool),
    question: Option<Question>,
    /// The focus to go back to after the question.
    asked_at: i32,
    job: Option<Job>,
    /// The folder has changed since it was read.
    stale: bool,
    /// The focus to keep when the folder was read again.
    keep: Option<i32>,
    /// The state of the USB drives that `places` shows.
    drives: u32,
}

pub fn attach(window: &MenuWindow) -> Rc<RefCell<Session>> {
    let media = window.global::<Media>();
    media.on_format_time(|seconds| timestamp(seconds.into()).into());
    // The language is there for the binding to notice a change of it.
    media.on_format_interval(|seconds, _| {
        let text = t("slides.interval").replace("{seconds}", &seconds.to_string());
        text.into()
    });
    if window.global::<Ui>().get_demo() {
        set_time(&media, 1720., 4320.);
    }
    let session = Rc::new(RefCell::new(Session {
        places: Vec::new(),
        location: Location::default(),
        history: Vec::new(),
        entries: Vec::new(),
        list: false,
        app: 3,
        kept: Default::default(),
        pending: None,
        playback: None,
        last_input: Instant::now(),
        last_photo: Instant::now(),
        order: Vec::new(),
        playing: None,
        position: None,
        picked: BTreeSet::new(),
        clipboard: Default::default(),
        question: None,
        asked_at: 0,
        job: None,
        stale: false,
        keep: None,
        drives: 0,
    }));
    let weak = window.as_weak();
    let state = session.clone();
    media.on_tick(move || state.borrow_mut().tick(&weak.unwrap()));
    let weak = window.as_weak();
    let state = session.clone();
    media.on_leave(move || state.borrow_mut().home(&weak.unwrap()));
    let state = session.clone();
    let weak = window.as_weak();
    window.global::<Ui>().on_pointer_activity(move || {
        let window = weak.unwrap();
        if matches!(window.global::<Ui>().get_page(), Page::Photos | Page::Video) {
            state.borrow_mut().wake(&window);
        }
    });
    let state = session.clone();
    let weak = window.as_weak();
    media.on_seek(move |ratio| {
        let window = weak.unwrap();
        let media = window.global::<Media>();
        state
            .borrow()
            .seek(&media, f64::from(ratio) * f64::from(media.get_seconds()));
    });
    session
}

pub fn handles(ui: &Ui) -> bool {
    ui.get_page() == Page::Video
        || (!ui.get_demo() && matches!(ui.get_page(), Page::Files | Page::List | Page::Photos))
}

/// The seconds a slideshow can show each photo.
const INTERVALS: [i32; 6] = [3, 5, 10, 20, 30, 60];

/// The two settings of a slideshow, by the focus id of their buttons.
pub fn slides(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    if id == 5 {
        ui.set_shuffle(!ui.get_shuffle());
    } else {
        let next = INTERVALS.iter().find(|&&s| s > ui.get_slide_seconds());
        ui.set_slide_seconds(*next.unwrap_or(&INTERVALS[0]));
    }
    crate::preferences::changed(window);
}

/// The photos in a random order after `first`, the one on the screen.
fn shuffle(mut photos: Vec<usize>, first: usize, mut random: impl FnMut() -> u32) -> Vec<usize> {
    if let Some(at) = photos.iter().position(|&index| index == first) {
        photos.swap(0, at);
    }
    for last in (2..photos.len()).rev() {
        photos.swap(last, 1 + random() as usize % last);
    }
    photos
}

/// The button beside `id` in Photos, from the switch of the slideshow on.
/// Previous and Next, 1 and 2, are for the mouse.
pub fn photo_button(id: i32, dx: i32) -> i32 {
    let row = [0, 4, 5, 3];
    let at = row.iter().position(|&button| button == id).unwrap_or(0) as i32;
    row[(at + dx).clamp(0, 3) as usize]
}

fn set_time(media: &Media, pos: f64, len: f64) {
    media.set_position(timestamp(pos).into());
    media.set_seconds(len as f32);
    media.set_duration(if len > 0. {
        timestamp(len).into()
    } else {
        "--:--".into()
    });
    media.set_progress(if len > 0. { (pos / len) as f32 } else { 0. });
}

fn timestamp(seconds: f64) -> String {
    let n = seconds.max(0.) as u64;
    if n < 3600 {
        format!("{:02}:{:02}", n / 60, n % 60)
    } else {
        format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
    }
}

impl Session {
    pub fn open(&mut self, window: &MenuWindow, app: i32) {
        self.show_places(window);
        self.app = app as usize;
        if let Some(kept) = self.kept[self.app - 1].take() {
            self.show_kept(window);
            return self.resume(window, kept);
        }
        self.history.clear();
        let place = match app {
            1 => 0,
            2 => 1,
            _ => 4,
        };
        self.browse(
            window,
            Location {
                path: self.places[place].1.clone(),
                place: place as i32,
                index: 0,
            },
            false,
        );
    }

    /// The first file shown, or Back in an empty folder.
    fn first(&self) -> i32 {
        if self.entries.is_empty() {
            10
        } else {
            FIRST_FILE
        }
    }

    fn show_places(&mut self, window: &MenuWindow) {
        let media = window.global::<Media>();
        self.drives = usb::changes();
        let (own, usb);
        (self.places, own, usb) = files::places(usb::own(), usb::mounted());
        let labels: Vec<slint::SharedString> = self
            .places
            .iter()
            .map(|(name, _)| name.as_str().into())
            .collect();
        media.set_places(ModelRc::from(labels.as_slice()));
        media.set_partitions(own as i32);
        media.set_usb(usb as i32);
        // A drive that came or went moves the rows.
        let same = |(_, path): &(String, PathBuf)| *path == self.location.path;
        if let Some(place) = self.places.iter().position(same) {
            self.location.place = place as i32;
            media.set_place(place as i32);
        }
    }

    /// Home leaves the app open. A video or slideshow pauses, and only the
    /// user starts it again. A copy goes on.
    pub fn home(&mut self, window: &MenuWindow) {
        // It has the focus, and one about a copy is asked again later.
        self.close_question(window);
        let ui = window.global::<Ui>();
        let media = window.global::<Media>();
        let page = ui.get_page();
        if matches!(page, Page::Files | Page::List) && ui.get_focus_id() >= FIRST_FILE {
            let row = media.get_offset() + ui.get_focus_id() - FIRST_FILE;
            self.location.index = row as usize;
        }
        self.send(Control::Pause(true));
        let film = self.playback.take().map(|playback| Film {
            playback,
            frame: media.get_frame(),
            position: media.get_progress() * media.get_seconds(),
            length: media.get_seconds(),
            // `quit` keeps them for the next start too, should this one end.
            playing: self.playing.clone(),
            reached: self.position,
        });
        self.kept[self.app - 1] = Some(Kept {
            page,
            list: self.list,
            location: std::mem::take(&mut self.location),
            history: std::mem::take(&mut self.history),
            entries: std::mem::take(&mut self.entries),
            film,
        });
        self.show_kept(window);
        self.quit(window);
    }

    fn resume(&mut self, window: &MenuWindow, kept: Kept) {
        (self.list, self.history) = (kept.list, kept.history);
        if matches!(kept.page, Page::Files | Page::List) {
            // The folder is read again, as a USB drive may be gone by now.
            return self.browse(window, kept.location, false);
        }
        (self.location, self.entries) = (kept.location, kept.entries);
        // Another app may have shuffled its photos or changed this folder.
        self.order.clear();
        self.stale = true;
        self.show_location(window);
        let Some(film) = kept.film else {
            return self.select(window, self.location.index);
        };
        let media = window.global::<Media>();
        if let Some(entry) = self.entries.get(self.location.index) {
            media.set_title(entry.name.as_str().into());
        }
        media.set_ready(film.frame.size().width > 0);
        media.set_frame(film.frame);
        media.set_dragging(false);
        set_time(&media, film.position.into(), film.length.into());
        self.playback = Some(film.playback);
        (self.playing, self.position) = (film.playing, film.reached);
        self.wake(window);
        go(&window.global::<Ui>(), Page::Video, 0);
    }

    fn show_kept(&self, window: &MenuWindow) {
        crate::show_kept(
            &window.global::<Ui>(),
            self.kept.each_ref().map(Option::is_some),
        );
    }

    /// Closes an app left open: Video 1, Photos 2 or Files 3.
    pub fn close(&mut self, window: &MenuWindow, app: usize) {
        self.kept[app - 1] = None;
        self.show_kept(window);
    }

    /// Closes the apps left open in a folder of the drive at `root`, which a
    /// paused video would keep busy.
    fn close_below(&mut self, window: &MenuWindow, root: &Path) {
        for kept in &mut self.kept {
            if kept
                .as_ref()
                .is_some_and(|kept| kept.location.path.starts_with(root))
            {
                *kept = None;
            }
        }
        self.show_kept(window);
    }

    /// Closes the app on the screen.
    pub fn quit(&mut self, window: &MenuWindow) {
        self.stop(window);
        self.pick(window, false);
        self.entries.clear();
        self.history.clear();
        window.global::<Media>().set_files(ModelRc::default());
        go(&window.global::<Ui>(), Page::Home, 3 + self.app as i32);
    }

    fn stop(&mut self, window: &MenuWindow) {
        self.remember();
        self.close_question(window);
        // Disconnecting the command channel stops and releases libmpv.
        self.playback = None;
        self.pending = None;
        let media = window.global::<Media>();
        media.set_frame(Image::default());
        media.set_ready(false);
        window.global::<Ui>().set_playing(false);
    }

    /// Keeps where the video is left.
    fn remember(&mut self) {
        if let Some((path, size)) = self.playing.take()
            && let Some((position, length)) = self.position.take()
            && let Some(dir) = crate::config_dir()
            && let Err(error) = positions::remember(&dir, &path, size, position, length)
        {
            eprintln!("positions: {error}");
        }
    }

    fn wake(&mut self, window: &MenuWindow) {
        self.last_input = Instant::now();
        window.global::<Media>().set_controls(true);
    }

    fn browse(&mut self, window: &MenuWindow, mut next: Location, remember: bool) {
        if !self
            .places
            .get(next.place as usize)
            .is_some_and(|(_, path)| *path == next.path)
            && let Some(place) = self.places.iter().position(|(_, path)| *path == next.path)
        {
            next.place = place as i32;
        }
        let same = self.location.path == next.path && self.location.place == next.place;
        // What could not be opened is tried again.
        if remember && same && !self.entries.is_empty() {
            return;
        }
        let old = std::mem::replace(&mut self.location, next);
        if remember && !same {
            self.history.push(old)
        }
        self.keep = None;
        self.stale = false;
        self.order.clear();
        self.entries.clear();
        self.pick(window, false);
        self.show_page(window, 0);
        self.show_location(window);
        window
            .global::<Media>()
            .set_empty(t("folder.loading").into());
        let path = self.location.path.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let language = crate::i18n::current();
        thread::spawn(move || {
            crate::i18n::use_language(language);
            let result = usb::open(&path).and_then(|path| match files::read(&path) {
                Ok(entries) => Ok((path, entries)),
                Err(error) if error.kind() == ErrorKind::PermissionDenied => Err("folder.denied"),
                Err(_) => Err("folder.error"),
            });
            let _ = tx.send(Load::Directory(result));
        });
    }

    /// The names of the folder and its place in the sidebar.
    fn show_location(&self, window: &MenuWindow) {
        let media = window.global::<Media>();
        let location = self.location.path.to_string_lossy();
        let folder = self
            .places
            .get(self.location.place as usize)
            .filter(|(_, p)| p == &self.location.path)
            .map(|(name, _)| name.replace('\n', " · "))
            .or_else(|| {
                let path = &self.location.path;
                let mut own = usb::own().into_iter();
                let part = own.find(|part| part.root() == *path || part.start == *path)?;
                Some(part.name)
            })
            .unwrap_or_else(|| {
                self.location
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        media.set_directory(if folder.is_empty() {
            "/".into()
        } else {
            folder.into()
        });
        let tail = location
            .chars()
            .rev()
            .take(60)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>();
        media.set_location(if tail.len() < location.len() {
            format!("…{tail}").into()
        } else {
            tail.into()
        });
        media.set_place(self.location.place);
        media.set_ejectable(manage::ejectable(&self.location.path));
    }

    fn back(&mut self, window: &MenuWindow) {
        if matches!(window.global::<Ui>().get_page(), Page::Video | Page::Photos) {
            self.stop(window);
            self.show_page(window, self.location.index);
        } else if window.global::<Media>().get_selecting() {
            self.pick(window, false);
            window.global::<Ui>().set_focus_id(self.first());
        } else if let Some(location) = self.history.pop() {
            self.browse(window, location, false)
        } else {
            // Back from where the app starts leaves nothing to come back to.
            self.quit(window)
        }
    }

    fn show_page(&mut self, window: &MenuWindow, index: usize) {
        let index = index.min(self.entries.len().saturating_sub(1));
        let offset = index / PAGE_SIZE * PAGE_SIZE;
        let media = window.global::<Media>();
        media.set_offset(offset as i32);
        media.set_count(self.entries.len() as i32);
        let mut thumbs = Vec::new();
        let rows: Vec<_> = self
            .entries
            .iter()
            .skip(offset)
            .take(PAGE_SIZE)
            .enumerate()
            .map(|(i, e)| {
                if e.kind == Kind::Photo {
                    thumbs.push((i, e.path.clone()))
                }
                FileItem {
                    name: e.name.as_str().into(),
                    detail: if e.kind == Kind::Other && e.path.extension().is_some_and(|s| s == "json") {
                        t("language.import").into()
                    } else {
                        e.detail.as_str().into()
                    },
                    kind: e.kind as i32,
                    picked: self.picked.contains(&(offset + i)),
                    ..Default::default()
                }
            })
            .collect();
        let focus = if self.question.is_some() {
            window.global::<Ui>().get_focus_id()
        } else if rows.is_empty() {
            10
        } else {
            FIRST_FILE + (index - offset) as i32
        };
        media.set_files(ModelRc::new(VecModel::from(rows)));
        go(
            &window.global::<Ui>(),
            if self.list { Page::List } else { Page::Files },
            focus,
        );
        if !self.entries.is_empty() {
            self.location.index = index;
            self.pending = None;
        }
        if !thumbs.is_empty() {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            thread::spawn(move || {
                for (i, path) in thumbs {
                    if let Ok(frame) = files::photo(&path, 320, 192)
                        && tx.send(Load::Thumbnail(i, frame)).is_err()
                    {
                        break;
                    }
                }
            });
        }
    }

    fn select(&mut self, window: &MenuWindow, index: usize) {
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        let path = entry.path.clone();
        let kind = entry.kind;
        self.location.index = index;
        if kind == Kind::Directory {
            self.browse(
                window,
                Location {
                    path,
                    place: self.location.place,
                    index: 0,
                },
                true,
            );
            return;
        }
        if kind == Kind::Other {
            if path.extension().is_some_and(|s| s == "json") && !window.global::<Ui>().get_demo() {
                let weak = window.as_weak();
                thread::spawn(move || {
                    let result = if crate::i18n::import(&path).is_some() {
                        "language.imported"
                    } else {
                        "language.invalid"
                    };
                    let _ = weak.upgrade_in_event_loop(move |w| w.set_message(t(result).into()));
                });
            } else {
                window.set_message(t("file.unsupported").into());
            }
            return;
        }
        if kind == Kind::Video {
            let dir = crate::config_dir();
            let from = dir.and_then(|dir| positions::find(&dir, &path, entry.size));
            return match from {
                Some(from) => self.ask(window, Question::Resume(index, from)),
                None => self.play(window, index, 0.),
            };
        }
        let media = window.global::<Media>();
        let ui = window.global::<Ui>();
        let slideshow = ui.get_page() == Page::Photos && ui.get_playing();
        media.set_title(entry.name.as_str().into());
        if slideshow {
            // Keep the last photo on screen while the next file decodes.
            media.set_ready(false);
        } else {
            self.stop(window);
            self.wake(window);
        }
        let photos = |e: &&Entry| e.kind == Kind::Photo;
        let number = self.entries[..=index].iter().filter(photos).count();
        let count = self.entries.iter().filter(photos).count();
        media.set_detail(
            t("photo.count")
                .replace("{number}", &number.to_string())
                .replace("{count}", &count.to_string())
                .into(),
        );
        ui.set_playing(slideshow);
        // The focus can be on the settings while the slideshow goes on.
        let focus = if slideshow { ui.get_focus_id() } else { 0 };
        go(&ui, Page::Photos, focus);
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let frame = files::photo(&path, 1920, 1080).map_err(|e| e.to_string());
            let _ = tx.send(Load::Photo(frame));
        });
    }

    /// Plays a video `from` seconds after its beginning.
    fn play(&mut self, window: &MenuWindow, index: usize, from: f64) {
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        let (path, size) = (entry.path.clone(), entry.size);
        let media = window.global::<Media>();
        let ui = window.global::<Ui>();
        media.set_title(entry.name.as_str().into());
        self.stop(window);
        self.wake(window);
        set_time(&media, 0., 0.);
        media.set_dragging(false);
        ui.set_playing(true);
        go(&ui, Page::Video, 0);
        let width = (window.window().size().width.clamp(640, 1920) / 32) * 32;
        self.position = None;
        self.playing = Some((path.clone(), size));
        let picture = (width, width * 9 / 16);
        self.playback = Some(video::start_at(path, picture, 100, from));
    }

    fn next_photo(&mut self, window: &MenuWindow, step: i32) {
        let ui = window.global::<Ui>();
        let photo = |index: &usize| self.entries[*index].kind == Kind::Photo;
        let mut photos: Vec<_> = (0..self.entries.len()).filter(photo).collect();
        let len = photos.len() as i32;
        if len < 2 {
            ui.set_playing(false);
            window.set_message(t("photo.last").into());
            return;
        }
        let current = self.location.index;
        let random = || getrandom::u32().unwrap_or_default();
        // Only a slideshow is shuffled. Looking through a folder goes by name.
        let shuffled = ui.get_playing() && ui.get_shuffle();
        if shuffled {
            // After the last one comes a new order.
            if !self.order.contains(&current) || step > 0 && self.order.last() == Some(&current) {
                self.order = shuffle(photos, current, random);
            }
            photos = self.order.clone();
        }
        let at = photos.iter().position(|&index| index == current);
        let next = (at.unwrap_or(0) as i32 + step).rem_euclid(len);
        self.select(window, photos[next as usize]);
    }

    fn send(&self, cmd: Control) {
        if let Some(player) = &self.playback {
            let _ = player.commands.send(cmd);
        }
    }

    fn seek(&self, media: &Media, seconds: f64) {
        let duration = f64::from(media.get_seconds());
        if duration > 0. {
            let target = seconds.clamp(0., (duration - 0.05).max(0.));
            set_time(media, target, duration);
            self.send(Control::SeekTo(target));
        }
    }

    fn skip(&self, media: &Media, direction: i32) {
        let step = direction * 10;
        if self.playback.is_some() {
            self.send(Control::Seek(step));
        } else {
            let pos = media.get_progress() * media.get_seconds();
            self.seek(media, f64::from(pos) + f64::from(step));
        }
    }

    fn tick(&mut self, window: &MenuWindow) {
        self.tick_job(window);
        let ui = window.global::<Ui>();
        let media = window.global::<Media>();
        while let Some(load) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match load {
                Load::Directory(result) => {
                    self.pending = None;
                    match result {
                        Ok((path, items)) => {
                            self.entries = items;
                            if path != self.location.path {
                                // Windows was opened and starts at its users.
                                self.location.path = path;
                                self.show_places(window);
                                self.show_location(window);
                            }
                            media.set_empty(t("folder.empty").into());
                            self.show_page(window, self.location.index);
                            if let Some(id) = self.keep.take() {
                                ui.set_focus_id(id);
                            }
                        }
                        Err(reason) => media.set_empty(t(reason).into()),
                    }
                }
                Load::Thumbnail(i, frame) => {
                    let rows = media.get_files();
                    if let Some(mut item) = rows.row_data(i) {
                        item.preview = Image::from_rgb8(frame);
                        item.loaded = true;
                        rows.set_row_data(i, item);
                    }
                }
                Load::Photo(result) => {
                    self.pending = None;
                    match result {
                        Ok(frame) => {
                            media.set_frame(Image::from_rgb8(frame));
                            media.set_ready(true);
                            self.last_photo = Instant::now();
                        }
                        Err(_) => {
                            self.back(window);
                            window.set_message(t("photo.error").into());
                        }
                    }
                }
            }
        }
        let mut subtitles = None;
        if let Some(player) = &self.playback {
            if let Ok(frame) = player.frames.try_recv() {
                media.set_frame(Image::from_rgb8(frame));
                media.set_ready(true);
            }
            for update in player.updates.try_iter() {
                match update {
                    #[cfg(test)]
                    Update::AudioRate(_) => {}
                    #[cfg(test)]
                    Update::Stats(rate, _, dropped, _) => {
                        *video::STATS.lock().unwrap() = (rate, dropped);
                    }
                    Update::Time(pos, len) => {
                        set_time(&media, pos, len);
                        // Both are 0 until the video has loaded.
                        if pos > 0. && len > 0. {
                            self.position = Some((pos, len));
                        }
                    }
                    Update::Subtitles(tracks) => subtitles = Some(tracks),
                    Update::End | Update::Error(_) => {
                        if matches!(update, Update::End)
                            && let Some((position, length)) = &mut self.position
                        {
                            *position = *length;
                        }
                        if let Update::Error(reason) = update {
                            eprintln!("libmpv: {reason}");
                            window.set_message(t("video.error").into());
                        }
                        self.back(window);
                        return;
                    }
                }
            }
        }
        match subtitles {
            Some(tracks) if tracks.is_empty() => window.set_message(t("subtitles.none").into()),
            Some(tracks) => self.ask(window, Question::Subtitles(tracks)),
            None => {}
        }
        if matches!(ui.get_page(), Page::Photos | Page::Video) {
            if self.last_input.elapsed() > Duration::from_secs(3)
                && !media.get_dragging()
                && (ui.get_playing() || ui.get_page() == Page::Photos)
            {
                if ui.get_focus_id() == media.get_timeline_id() {
                    ui.set_focus_id(media.get_last_button());
                }
                // Left and Right change the photo again.
                if ui.get_page() == Page::Photos {
                    ui.set_focus_id(0);
                }
                media.set_controls(false);
            }
            if ui.get_page() == Page::Photos
                && media.get_ready()
                && ui.get_playing()
                && self.last_photo.elapsed().as_secs() >= ui.get_slide_seconds() as u64
            {
                self.next_photo(window, 1);
            }
        }
    }

    pub fn activate(&mut self, window: &MenuWindow, id: i32) {
        let ui = window.global::<Ui>();
        let media = window.global::<Media>();
        self.wake(window);
        if self.question.is_some() {
            return self.answer(window, id);
        }
        if matches!(ui.get_page(), Page::Video | Page::Photos) {
            match (ui.get_page(), id) {
                (_, 0) => {
                    ui.set_playing(!ui.get_playing());
                    self.last_photo = Instant::now();
                    self.send(Control::Pause(!ui.get_playing()));
                }
                (Page::Photos, 1 | 2) => self.next_photo(window, if id == 1 { -1 } else { 1 }),
                (Page::Video, 1 | 2) => self.skip(&media, if id == 1 { -1 } else { 1 }),
                (Page::Photos, 4 | 5) => {
                    self.order.clear();
                    slides(window, id);
                }
                (Page::Video, id) if id == media.get_timeline_id() => {
                    ui.set_focus_id(media.get_last_button())
                }
                (Page::Video, 3) => self.send(Control::Subtitles),
                (Page::Video, 4 | 5) => {
                    crate::navigation::volume(window, if id == 4 { -1 } else { 1 })
                }
                _ if ui.get_demo() => go(&ui, Page::Home, 3),
                _ => self.back(window),
            }
            return;
        }
        let offset = media.get_offset() as usize;
        match id {
            0..=7 if media.get_selecting() => self.picked_action(window, id),
            0..=7 => {
                if let Some((_, path)) = self.places.get(id as usize) {
                    self.browse(
                        window,
                        Location {
                            path: path.clone(),
                            place: id,
                            index: 0,
                        },
                        true,
                    )
                }
            }
            8 => self.home(window),
            10 => self.back(window),
            11 => {
                if let Some(parent) = self.location.path.parent() {
                    self.browse(
                        window,
                        Location {
                            path: parent.to_owned(),
                            place: -1,
                            index: 0,
                        },
                        true,
                    );
                }
            }
            12 | 13 => {
                self.list = id == 13;
                go(&ui, if self.list { Page::List } else { Page::Files }, id);
            }
            14 if offset > 0 => self.show_page(window, offset - PAGE_SIZE),
            15 if offset + PAGE_SIZE < self.entries.len() => {
                self.show_page(window, offset + PAGE_SIZE)
            }
            16 if !self.entries.is_empty() => {
                self.pick(window, true);
                ui.set_focus_id(self.first());
            }
            PASTE => self.paste(window),
            18 => self.eject(window),
            FIRST_FILE.. => {
                let index = offset + (id - FIRST_FILE) as usize;
                if media.get_selecting() {
                    self.toggle(window, index);
                } else {
                    self.select(window, index);
                }
            }
            _ => {}
        }
    }

    pub fn key(&mut self, window: &MenuWindow, text: &str) {
        let Some(c) = text.chars().next() else { return };
        let ui = window.global::<Ui>();
        let id = ui.get_focus_id();
        let is = |key: Key| c == char::from(key);
        let media = window.global::<Media>();
        let hidden = !media.get_controls();
        if ui.get_demo()
            && (is(Key::Home)
                || is(Key::Escape)
                || is(Key::Backspace)
                || [Key::F5, Key::F6, Key::F7, Key::F8, Key::F9]
                    .into_iter()
                    .any(is))
        {
            crate::navigation::key(window, text);
            return;
        }
        self.wake(window);
        if self.question.is_some() && !is(Key::Home) {
            let dy = i32::from(is(Key::DownArrow)) - i32::from(is(Key::UpArrow));
            let back = is(Key::Escape) || is(Key::Backspace);
            return self.question_key(window, dy, is(Key::Return) || c == ' ', back);
        }
        if hidden && matches!(ui.get_page(), Page::Video | Page::Photos) && is(Key::Return) {
            ui.set_focus_id(0);
            return;
        }
        if is(Key::Escape) || is(Key::Backspace) {
            self.back(window);
            return;
        }
        if is(Key::Home) {
            self.home(window);
            return;
        }
        let player = matches!(ui.get_page(), Page::Video | Page::Photos);
        if is(Key::Return) || c == ' ' {
            self.activate(window, if player && c == ' ' { 0 } else { id });
            return;
        }
        let dx = i32::from(is(Key::RightArrow)) - i32::from(is(Key::LeftArrow));
        let dy = i32::from(is(Key::DownArrow)) - i32::from(is(Key::UpArrow));
        if ui.get_page() == Page::Video {
            let timeline = media.get_timeline_id();
            if id == timeline {
                if dy > 0 {
                    ui.set_focus_id(media.get_last_button());
                } else if dx != 0 {
                    self.skip(&media, dx);
                }
            } else if dy < 0 {
                media.set_last_button(id);
                ui.set_focus_id(timeline);
            } else if dx != 0 {
                ui.set_focus_id((id + dx).clamp(0, timeline - 1));
            }
            return;
        }
        if ui.get_page() == Page::Photos {
            // Down goes to the settings of the slideshow, Up leaves them.
            match id {
                3.. if dx != 0 => ui.set_focus_id(photo_button(id, dx)),
                3.. if dy < 0 => ui.set_focus_id(0),
                0..=2 if dy > 0 => ui.set_focus_id(4),
                0..=2 if dx != 0 => self.activate(window, if dx < 0 { 1 } else { 2 }),
                _ => {}
            }
            return;
        }
        if is(Key::PageUp) || is(Key::PageDown) {
            self.activate(window, if is(Key::PageUp) { 14 } else { 15 });
            return;
        }
        let dx = if ui.get_rtl() { -dx } else { dx };
        if dx == 0 && dy == 0 {
            return;
        }
        let len = media.get_files().row_count() as i32;
        let cols = if self.list { 1 } else { 4 };
        let picking = media.get_selecting();
        // The column beside the files has the places or what to do with the
        // picked files.
        let (last_place, beside) = if picking {
            (4, 1)
        } else {
            (self.places.len() as i32 - 1, self.location.place.max(0))
        };
        // The buttons above the files, those that are shown.
        let paste = media.get_clipboard() > 0 || !media.get_task().is_empty();
        let mut above = vec![10, 11];
        above.extend((!picking && len > 0).then_some(16));
        above.extend((!picking && paste).then_some(PASTE));
        above.extend([12, 13]);
        let next = match id {
            0..=8 if dx > 0 => {
                if len == 0 {
                    10
                } else {
                    FIRST_FILE
                }
            }
            8 if dy < 0 => last_place,
            0..=8 if dy > 0 && id >= last_place => 8,
            0..=8 => (id + dy).clamp(0, last_place),
            10 if dx < 0 => beside,
            18 if dy > 0 => 10,
            18 => id,
            _ if above.contains(&id) && dy < 0 && media.get_ejectable() => 18,
            _ if above.contains(&id) && dy > 0 && len > 0 => FIRST_FILE,
            _ if above.contains(&id) => {
                let at = above.iter().position(|&shown| shown == id).unwrap_or(0) as i32;
                above[(at + dx).clamp(0, above.len() as i32 - 1) as usize]
            }
            FIRST_FILE.. => {
                let local = id - FIRST_FILE;
                if dx < 0 && local % cols == 0 {
                    beside
                } else if dy < 0 && local < cols && media.get_offset() == 0 {
                    10
                } else {
                    let index = media.get_offset() + local + dx + cols * dy;
                    let dest = index.clamp(0, media.get_count() - 1);
                    if dest < media.get_offset() || dest >= media.get_offset() + len {
                        self.show_page(window, dest as usize);
                        return;
                    }
                    FIRST_FILE + dest - media.get_offset()
                }
            }
            _ => {
                if len > 0 {
                    FIRST_FILE
                } else {
                    10
                }
            }
        };
        ui.set_focus_id(next);
    }
}

#[cfg(test)]
mod tests;
