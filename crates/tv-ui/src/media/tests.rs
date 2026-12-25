//! Files as a user goes through it: with the arrows, OK and Back.
use super::manage::FIRST_ANSWER;
use super::*;
use std::fs;

struct Tv {
    window: MenuWindow,
    session: Rc<RefCell<Session>>,
    dir: tempfile::TempDir,
}

impl Tv {
    /// Shows the folder `a`, which has two photos and a folder, beside `b`.
    fn new() -> Self {
        i_slint_backend_testing::init_no_event_loop();
        let window = MenuWindow::new().unwrap();
        let session = attach(&window);
        let tv = Self {
            window,
            session,
            dir: tempfile::tempdir().unwrap(),
        };
        for name in ["a", "a/Trip", "b"] {
            fs::create_dir(tv.path(name)).unwrap();
        }
        for name in ["a/1.jpg", "a/2.jpg", "a/Trip/3.jpg"] {
            fs::write(tv.path(name), name).unwrap();
        }
        let places = ["a", "b"].map(|name| (name.to_owned(), tv.path(name)));
        tv.session.borrow_mut().places = places.into();
        tv.go(0);
        tv
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn names(&self, folder: &str) -> Vec<String> {
        let entries = fs::read_dir(self.path(folder)).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    fn ui(&self) -> Ui<'_> {
        self.window.global::<Ui>()
    }

    fn media(&self) -> Media<'_> {
        self.window.global::<Media>()
    }

    fn press(&self, key: Key) {
        let text = char::from(key).to_string();
        self.session.borrow_mut().key(&self.window, &text);
    }

    /// OK on the control with this focus id.
    fn ok(&self, id: i32) {
        self.ui().set_focus_id(id);
        self.press(Key::Return);
    }

    /// OK on the answer with this text.
    fn choose(&self, id: &str) {
        let answers = self.media().get_answers();
        let row = answers.iter().position(|answer| answer == t(id)).unwrap();
        self.ok(FIRST_ANSWER + row as i32);
    }

    fn wait(&self, what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(2));
            self.session.borrow_mut().tick(&self.window);
        }
    }

    /// Opens a place and waits for its files.
    fn go(&self, place: i32) {
        self.ui().set_page(Page::Files);
        self.session.borrow_mut().activate(&self.window, place);
        if self.media().get_files().row_count() == 0 {
            let path = self.session.borrow().places[place as usize].clone();
            let next = Location {
                path: path.1,
                place,
                index: 0,
            };
            self.session.borrow_mut().browse(&self.window, next, false);
        }
        self.loaded();
    }

    fn loaded(&self) {
        self.wait("the folder", || {
            let session = self.session.borrow();
            session.job.is_none() && !session.stale && self.media().get_empty() == t("folder.empty")
        });
    }

    /// Picks the files in these rows and copies or cuts them.
    fn pick(&self, rows: &[i32], action: i32) {
        self.ok(16);
        assert!(self.media().get_selecting());
        for row in rows {
            self.ok(FIRST_FILE + row);
        }
        assert_eq!(self.media().get_picked(), rows.len() as i32);
        self.ok(action);
    }

    fn asks(&self, title: &str) {
        self.wait(title, || {
            self.media().get_ask() == t(title).replace("{name}", "1.jpg").as_str()
        });
    }
}

const COPY: i32 = 1;
const CUT: i32 = 2;
const DELETE: i32 = 3;

#[test]
fn picked_files_are_copied_and_can_be_pasted_again() {
    let tv = Tv::new();
    // Trip, the folder, comes first.
    tv.pick(&[0, 1], COPY);
    assert!(!tv.media().get_selecting());
    assert_eq!(
        (tv.media().get_clipboard(), tv.ui().get_focus_id()),
        (2, PASTE)
    );
    tv.go(1);
    tv.ok(PASTE);
    assert!(tv.media().get_busy());
    assert_eq!(tv.media().get_ask(), t("transfer.copying"));
    tv.loaded();
    assert_eq!(tv.names("b"), ["1.jpg", "Trip"]);
    assert_eq!(tv.text("b/Trip/3.jpg"), "a/Trip/3.jpg");
    assert_eq!(tv.names("a"), ["1.jpg", "2.jpg", "Trip"]);
    // The list shows them, and nothing is left on the screen of the work.
    assert_eq!(tv.media().get_count(), 2);
    assert!(!tv.media().get_busy() && tv.media().get_task().is_empty());
    assert!(tv.media().get_ask().is_empty());
    assert_eq!(tv.window.get_message(), t("transfer.done"));
    assert_eq!(tv.media().get_clipboard(), 2);
}

#[test]
fn a_clash_asks_and_replaces_only_after_a_second_yes() {
    let tv = Tv::new();
    for name in ["b/1.jpg", "b/2.jpg"] {
        fs::write(tv.path(name), "old").unwrap();
    }
    tv.pick(&[1, 2], CUT);
    tv.go(1);
    tv.ok(PASTE);
    tv.asks("clash.title");
    // Nothing is written while it waits, so PC TV may sleep.
    assert!(!tv.media().get_busy());
    assert_eq!(tv.ui().get_focus_id(), FIRST_ANSWER);
    tv.choose("clash.all");
    assert_eq!(tv.media().get_marked(), 3);
    tv.choose("clash.replace");
    tv.asks("replace.title");
    assert_eq!(tv.media().get_ask_text(), t("replace.all"));
    // OK by mistake, or Back, only goes back to the choice.
    tv.press(Key::Return);
    tv.asks("clash.title");
    tv.choose("clash.replace");
    tv.press(Key::Escape);
    tv.asks("clash.title");
    assert_eq!(tv.text("b/1.jpg"), "old");
    tv.choose("clash.replace");
    tv.choose("clash.replace");
    tv.loaded();
    assert_eq!(
        (tv.text("b/1.jpg"), tv.text("b/2.jpg")),
        ("a/1.jpg".into(), "a/2.jpg".into())
    );
    assert_eq!(tv.names("a"), ["Trip"]);
    // What was cut can be pasted once.
    assert_eq!(tv.media().get_clipboard(), 0);
}

#[test]
fn a_clash_waits_while_the_user_is_elsewhere() {
    let tv = Tv::new();
    fs::write(tv.path("b/1.jpg"), "old").unwrap();
    tv.pick(&[1], COPY);
    tv.go(1);
    tv.ok(PASTE);
    tv.press(Key::Home);
    assert_eq!(tv.ui().get_page(), Page::Home);
    tv.wait("the question", || {
        tv.window.get_message() == t("transfer.asks")
    });
    assert!(tv.media().get_ask().is_empty());
    tv.ui().set_page(Page::Files);
    tv.asks("clash.title");
    // Back cancels and leaves everything as it was.
    tv.press(Key::Escape);
    tv.wait("the end", || tv.session.borrow().job.is_none());
    assert_eq!(tv.window.get_message(), t("fault.cancelled"));
    assert_eq!(
        (tv.names("b"), tv.text("b/1.jpg")),
        (vec!["1.jpg".into()], "old".into())
    );
    assert_eq!(tv.names("a").len(), 3);
}

#[test]
fn what_was_cut_can_be_pasted_again_only_if_it_is_still_there() {
    let tv = Tv::new();
    fs::write(tv.path("b/2.jpg"), "old").unwrap();
    tv.pick(&[1, 2], CUT);
    tv.go(1);
    tv.ok(PASTE);
    tv.wait("the question", || tv.media().get_answers().row_count() == 4);
    assert_eq!(tv.media().get_clipboard(), 0);
    tv.choose("cancel");
    tv.loaded();
    // 1.jpg was moved before the question about 2.jpg.
    assert_eq!((tv.names("a").len(), tv.text("b/2.jpg")), (2, "old".into()));
    assert_eq!(tv.media().get_clipboard(), 1);
    tv.ok(PASTE);
    tv.wait("the question", || tv.media().get_answers().row_count() == 4);
    tv.choose("clash.rename");
    tv.loaded();
    assert_eq!(tv.names("b"), ["1.jpg", "2 (2).jpg", "2.jpg"]);
    assert_eq!((tv.names("a").len(), tv.media().get_clipboard()), (1, 0));
}

#[test]
fn deleting_asks_first_and_keeps_the_places() {
    let tv = Tv::new();
    tv.pick(&[1], DELETE);
    assert_eq!(tv.media().get_ask(), t("delete.title"));
    // The focus is on Cancel.
    tv.press(Key::Return);
    assert!(tv.media().get_ask().is_empty() && tv.media().get_selecting());
    assert_eq!(tv.names("a").len(), 3);
    tv.ok(DELETE);
    tv.press(Key::Escape);
    assert_eq!(tv.names("a").len(), 3);
    tv.ok(DELETE);
    tv.choose("delete");
    tv.loaded();
    assert_eq!(tv.names("a"), ["2.jpg", "Trip"]);
    assert_eq!(tv.media().get_count(), 2);
    // On a file, not on a place in the sidebar.
    assert_eq!(tv.ui().get_focus_id(), FIRST_FILE);

    // A folder that is one of the places stays.
    let trip = ("Trip".into(), tv.path("a/Trip"));
    tv.session.borrow_mut().places.push(trip);
    tv.pick(&[0], DELETE);
    tv.choose("delete");
    tv.loaded();
    assert_eq!(
        tv.window.get_message(),
        t("fault.fixed").replace("{name}", "Trip")
    );
    assert_eq!(tv.names("a/Trip"), ["3.jpg"]);
}

#[test]
fn nothing_can_be_changed_on_a_partition() {
    let tv = Tv::new();
    tv.pick(&[1], CUT);
    // As if it was open, with the files of `a`.
    tv.session.borrow_mut().location.path = Path::new(usb::PARTITIONS).join("sda3");
    tv.ok(PASTE);
    assert_eq!(tv.window.get_message(), t("fault.readonly"));
    assert_eq!(tv.media().get_clipboard(), 1);
    for action in [CUT, DELETE] {
        tv.window.set_message("".into());
        tv.pick(&[2], action);
        assert_eq!(tv.window.get_message(), t("fault.readonly"));
        assert!(tv.media().get_ask().is_empty());
        tv.press(Key::Escape);
    }
    tv.pick(&[2], COPY);
    assert!(tv.session.borrow().clipboard.0[0].ends_with("2.jpg"));
    assert_eq!(tv.names("a").len(), 3);
    assert!(!manage::ejectable(&tv.session.borrow().location.path));
}

/// The system part here lacks the helper.
#[test]
fn a_partition_that_does_not_open_says_why() {
    let tv = Tv::new();
    usb::pretend("sda3");
    let path = Path::new(usb::PARTITIONS).join("sda3");
    tv.session.borrow_mut().places.push(("NTFS".into(), path));
    let steps = tv.session.borrow().history.len() + 1;
    // Chosen again it is tried again, and Back still leads to `a`.
    for _ in 0..2 {
        tv.ui().set_focus_id(2);
        tv.session.borrow_mut().activate(&tv.window, 2);
        assert_eq!(tv.media().get_empty(), t("folder.loading"));
        tv.wait("the reason", || {
            tv.media().get_empty() == t("partition.old")
        });
    }
    assert_eq!(tv.session.borrow().history.len(), steps);
}

#[test]
fn picking_works_with_the_arrows_alone() {
    let tv = Tv::new();
    let focus = || tv.ui().get_focus_id();
    let press = |key| {
        tv.press(key);
        focus()
    };
    assert_eq!(focus(), FIRST_FILE);
    assert_eq!(press(Key::UpArrow), 10);
    assert_eq!(press(Key::RightArrow), 11);
    assert_eq!(press(Key::RightArrow), 16);
    // Nothing to paste, so the next ones are the two views.
    assert_eq!(press(Key::RightArrow), 12);
    assert_eq!(press(Key::LeftArrow), 16);
    assert_eq!(press(Key::Return), FIRST_FILE);
    tv.press(Key::Return);
    assert_eq!(tv.media().get_picked(), 1);
    // OK again takes it back, and it opens nothing.
    tv.press(Key::Return);
    assert_eq!(
        (tv.media().get_picked(), tv.ui().get_page()),
        (0, Page::Files)
    );
    // Copy is the first to the left, Select all above it.
    assert_eq!(press(Key::LeftArrow), COPY);
    tv.press(Key::Return);
    assert_eq!(tv.window.get_message(), t("files.none"));
    assert_eq!(press(Key::UpArrow), 0);
    tv.press(Key::Return);
    assert_eq!(tv.media().get_picked(), 3);
    assert!(tv.media().get_files().iter().all(|file| file.picked));
    for id in [1, 2, 3, 4, 8] {
        assert_eq!(press(Key::DownArrow), id);
    }
    // Back ends it without leaving the folder.
    tv.press(Key::Escape);
    assert!(!tv.media().get_selecting());
    assert_eq!((tv.media().get_picked(), focus()), (0, FIRST_FILE));
    assert!(tv.media().get_files().iter().all(|file| !file.picked));

    tv.pick(&[1], COPY);
    assert_eq!(press(Key::LeftArrow), 16);
    assert_eq!(press(Key::UpArrow), 16);
    tv.media().set_ejectable(true);
    assert_eq!(press(Key::UpArrow), 18);
    assert_eq!(press(Key::DownArrow), 10);
}

#[test]
fn a_question_takes_the_arrows_and_back() {
    let tv = Tv::new();
    let mut session = tv.session.borrow_mut();
    session.ask(&tv.window, Question::Resume(1, 754.));
    drop(session);
    let resume = t("video.resume").replace("{time}", "12:34");
    assert_eq!(
        tv.media().get_answers().row_data(0).unwrap(),
        resume.as_str()
    );
    for (key, id) in [
        (Key::DownArrow, 101),
        (Key::DownArrow, 101),
        (Key::UpArrow, 100),
    ] {
        tv.press(key);
        assert_eq!(tv.ui().get_focus_id(), id);
    }
    // Another click than on an answer does nothing.
    tv.session.borrow_mut().activate(&tv.window, FIRST_FILE);
    assert!(!tv.media().get_ask().is_empty());
    tv.press(Key::Escape);
    assert!(tv.media().get_ask().is_empty());
    assert_eq!(
        (tv.ui().get_page(), tv.ui().get_focus_id()),
        (Page::Files, FIRST_FILE)
    );
}

#[test]
fn a_held_ok_does_not_answer_the_next_question() {
    use slint::platform::WindowEvent;
    i_slint_backend_testing::init_no_event_loop();
    let window = crate::dashboard(false).unwrap();
    window.show().unwrap();
    let ui = window.global::<Ui>();
    // OK here shows the files as a list, so it can be seen whether it arrives.
    go(&ui, Page::Files, 13);
    let text: slint::SharedString = Key::Return.into();
    // Nor does it open a file once the last question is answered.
    for ask in ["?", ""] {
        window.global::<Media>().set_ask(ask.into());
        let repeated = WindowEvent::KeyPressRepeated { text: text.clone() };
        window.window().dispatch_event(repeated);
        assert_eq!(ui.get_page(), Page::Files);
    }
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text });
    assert_eq!(ui.get_page(), Page::List);
    window.hide().unwrap();
}

#[test]
fn a_subtitle_track_is_chosen_from_a_list() {
    let tv = Tv::new();
    let (_frames, frames) = mpsc::sync_channel(1);
    let (send, updates) = mpsc::channel();
    let (commands, sent) = mpsc::channel();
    tv.session.borrow_mut().playback = Some(Playback {
        frames,
        updates,
        commands,
    });
    go(&tv.ui(), Page::Video, 3);
    tv.press(Key::Return);
    assert!(matches!(sent.try_recv(), Ok(Control::Subtitles)));
    send.send(Update::Subtitles(Vec::new())).unwrap();
    tv.wait("no tracks", || {
        tv.window.get_message() == t("subtitles.none")
    });
    let track = |id, title: &str, language: &str, shown| video::Track {
        id,
        title: title.into(),
        language: language.into(),
        shown,
    };
    let tracks = vec![track(1, "", "", false), track(4, "Forced", "cze", true)];
    send.send(Update::Subtitles(tracks)).unwrap();
    tv.wait("the list", || !tv.media().get_ask().is_empty());
    let answers: Vec<_> = tv.media().get_answers().iter().collect();
    let first = t("subtitles.track").replace("{number}", "1");
    assert_eq!(
        answers,
        [t("subtitles.off"), first.as_str(), "Forced · cze"]
    );
    // The focus is on the one in use.
    assert_eq!((tv.media().get_marked(), tv.ui().get_focus_id()), (2, 102));
    tv.press(Key::UpArrow);
    tv.press(Key::Return);
    assert!(matches!(sent.try_recv(), Ok(Control::Subtitle(Some(1)))));
    assert_eq!(
        (tv.ui().get_page(), tv.ui().get_focus_id()),
        (Page::Video, 3)
    );
}

#[test]
fn a_shuffled_slideshow_shows_every_photo_once() {
    let mut seed = 7u32;
    let mut random = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        seed >> 16
    };
    let photos: Vec<usize> = (3..40).collect();
    let order = shuffle(photos.clone(), 11, &mut random);
    assert_eq!(order[0], 11);
    assert_ne!(order, photos);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, photos);
    assert_ne!(shuffle(photos, 11, &mut random), order);
    assert_eq!(shuffle(vec![5], 5, random), [5]);
}

#[test]
fn a_slideshow_changes_its_interval_and_order() {
    let tv = Tv::new();
    for number in 4..20 {
        fs::write(tv.path(&format!("b/{number}.jpg")), "").unwrap();
    }
    tv.go(1);
    let show = |on| {
        go(&tv.ui(), Page::Photos, 0);
        tv.ui().set_playing(on);
        tv.ui().set_shuffle(true);
    };
    let step = || {
        tv.session.borrow_mut().next_photo(&tv.window, 1);
        tv.session.borrow().location.index
    };
    show(true);
    let mut seen = BTreeSet::from([0]);
    let order: Vec<_> = (0..15).map(|_| step()).collect();
    seen.extend(&order);
    assert_eq!(seen.len(), 16);
    // Previous goes back in the same order.
    tv.session.borrow_mut().next_photo(&tv.window, -1);
    assert_eq!(tv.session.borrow().location.index, order[13]);
    // Without the slideshow the photos go by name.
    show(false);
    let now = tv.session.borrow().location.index;
    assert_eq!(step(), (now + 1) % 16);

    show(false);
    tv.ui().set_slide_seconds(5);
    for (key, id) in [
        (Key::DownArrow, 4),
        (Key::RightArrow, 5),
        (Key::RightArrow, 3),
        (Key::RightArrow, 3),
        (Key::LeftArrow, 5),
        (Key::UpArrow, 0),
    ] {
        tv.press(key);
        assert_eq!(tv.ui().get_focus_id(), id);
    }
    // The preview saves nothing.
    tv.ui().set_demo(true);
    let every = |_| {
        slides(&tv.window, 4);
        tv.ui().get_slide_seconds()
    };
    assert_eq!([(); 6].map(every), [10, 20, 30, 60, 3, 5]);
}

#[test]
fn a_video_left_open_keeps_its_place_and_frees_an_ejected_drive() {
    let tv = Tv::new();
    let film = (tv.path("a/film.mkv"), 7);
    let start = || {
        let mut session = tv.session.borrow_mut();
        session.app = 1;
        session.playback = Some(Playback {
            frames: mpsc::sync_channel(1).1,
            updates: mpsc::channel().1,
            commands: mpsc::channel().0,
        });
        session.playing = Some(film.clone());
        // Of a slideshow in another folder.
        session.order = vec![40, 41];
        session.location.path = tv.path("a");
        go(&tv.ui(), Page::Video, 0);
    };
    start();
    tv.press(Key::Home);
    assert!(tv.session.borrow().playing.is_none());
    tv.session.borrow_mut().open(&tv.window, 1);
    assert_eq!(tv.ui().get_page(), Page::Video);
    let session = tv.session.borrow();
    assert_eq!(session.playing.as_ref(), Some(&film));
    assert!(session.playback.is_some() && session.order.is_empty());
    // The folder may have changed meanwhile.
    assert!(session.stale);
    drop(session);
    tv.press(Key::Home);
    let kept = |root: &str| {
        let mut session = tv.session.borrow_mut();
        session.close_below(&tv.window, &tv.path(root));
        session.kept[0].is_some()
    };
    assert_eq!((kept("b"), kept("a")), (true, false));
}
