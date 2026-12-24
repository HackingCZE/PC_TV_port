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
