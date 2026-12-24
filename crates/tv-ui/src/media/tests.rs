//! Files as a user goes through it: with the arrows, OK and Back.
use super::manage::FIRST_ANSWER;
use super::*;
use std::fs;
use std::path::Path;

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
