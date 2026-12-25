//! Add or remove apps: the few that PC TV offers, a question about each and one
//! installation at a time, which goes on while other pages are open.
use super::flathub::{self, Fault, Offer, Stop, Task};
use crate::{Apps, MenuWindow, Page, StoreApp, Ui, navigation, t};
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

/// The buttons of the question have these focus ids, the apps those from 0.
pub const BUTTONS: i32 = 20;

struct Job {
    index: usize,
    task: Task,
    percent: u8,
    stop: Arc<Stop>,
}

#[derive(Default)]
struct Store {
    offers: Vec<Offer>,
    job: Option<Job>,
    /// The app that a question is open for, and whether it is about removing it.
    chosen: Option<usize>,
    removing: bool,
    /// How the last task of an app ended.
    note: Option<(usize, String)>,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::default();
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Open,
    Install,
    Update,
    /// Asks first.
    Remove,
    RemoveNow,
    Stop,
    Back,
}

impl Button {
    fn caption(self) -> &'static str {
        t(match self {
            Self::Open => "open",
            Self::Install => "app.install",
            Self::Update => "app.update",
            Self::Remove | Self::RemoveNow => "app.remove",
            Self::Stop => "app.stop",
            Self::Back => "back",
        })
    }
}

/// The buttons for an app. `job` is what goes on, and whether with this app.
fn buttons(installed: bool, removing: bool, job: Option<(Task, bool)>) -> Vec<Button> {
    use Button::*;
    match (installed, job) {
        // An app half removed would not start, so that is not stopped.
        (_, Some((Task::Remove, true))) => vec![Back],
        (_, Some((_, true))) => vec![Stop, Back],
        (true, Some(_)) => vec![Open, Back],
        (false, Some(_)) => vec![Back],
        // The focus opens on the way back.
        (true, None) if removing => vec![Back, RemoveNow],
        (true, None) => vec![Open, Update, Remove, Back],
        (false, None) => vec![Install, Back],
    }
}

fn installed(id: &str) -> Option<super::Installed> {
    super::TILES.with_borrow(|tiles| tiles.installed.iter().find(|app| app.app.id == id).cloned())
}

impl Store {
    fn buttons(&self, index: usize) -> Vec<Button> {
        let job = self.job.as_ref().map(|job| (job.task, job.index == index));
        buttons(
            installed(&self.offers[index].id).is_some(),
            self.removing,
            job,
        )
    }

    fn row(&self, index: usize) -> StoreApp {
        let offer = &self.offers[index];
        let installed = installed(&offer.id);
        let job = self.job.as_ref().filter(|job| job.index == index);
        StoreApp {
            name: offer.name.as_str().into(),
            about: t(&offer.about).into(),
            state: match (job, &installed) {
                (Some(job), _) if job.task != Task::Remove => format!("{} %", job.percent).into(),
                (Some(_), _) => "…".into(),
                (None, Some(_)) => t("app.installed").into(),
                (None, None) => flathub::size(offer.download).into(),
            },
            icon: installed.map(|app| app.icon).unwrap_or_default(),
        }
    }

    /// What the open question says.
    fn text(&self, index: usize) -> String {
        let offer = &self.offers[index];
        match &self.job {
            Some(job) if job.index == index && job.task == Task::Remove => t("app.removing").into(),
            Some(job) if job.index == index => {
                t("app.progress").replace("{percent}", &job.percent.to_string())
            }
            Some(_) => t("app.busy").into(),
            None if self.removing => t("app.remove.ask").replace("{app}", &offer.name),
            None => match &self.note {
                Some((of, note)) if *of == index => note.clone(),
                _ if installed(&offer.id).is_some() => t("app.installed").into(),
                _ => t("app.size").replace("{size}", &flathub::size(offer.download)),
            },
        }
    }
}

/// Shows the state of the store. The focus stays on a button that is there.
pub fn draw(menu: &MenuWindow) {
    let apps = menu.global::<Apps>();
    let ui = menu.global::<Ui>();
    STORE.with_borrow(|store| {
        let job = store.job.as_ref();
        apps.set_working(job.is_some());
        let rows: Vec<_> = (0..store.offers.len())
            .map(|index| store.row(index))
            .collect();
        apps.set_store(ModelRc::from(rows.as_slice()));
        apps.set_chosen(store.chosen.map_or(-1, |index| index as i32));
        let Some(index) = store.chosen else { return };
        let captions = store
            .buttons(index)
            .into_iter()
            .map(|button| button.caption().into());
        let captions: Vec<SharedString> = captions.collect();
        let percent = job.filter(|job| job.index == index && job.task != Task::Remove);
        apps.set_percent(percent.map_or(-1, |job| job.percent.into()));
        apps.set_text(store.text(index).into());
        if ui.get_page() == Page::Store {
            let last = BUTTONS + captions.len() as i32 - 1;
            navigation::go(&ui, Page::Store, ui.get_focus_id().clamp(BUTTONS, last));
        }
        apps.set_buttons(ModelRc::from(captions.as_slice()));
    });
}

pub fn open(menu: &MenuWindow) {
    STORE.with_borrow_mut(|store| {
        if store.offers.is_empty() {
            store.offers = flathub::offers();
        }
        store.chosen = None;
        store.removing = false;
    });
    navigation::go(&menu.global::<Ui>(), Page::Store, 0);
    draw(menu);
}

/// How many controls are side by side in each row, for `navigation`.
pub fn rows(menu: &MenuWindow) -> Vec<i32> {
    let apps = menu.global::<Apps>();
    if apps.get_chosen() >= 0 {
        return vec![apps.get_buttons().row_count() as i32];
    }
    let count = apps.get_store().row_count() as i32;
    (0..count)
        .step_by(2)
        .map(|row| (count - row).min(2))
        .collect()
}

/// Back closes the question first, and then the page.
pub fn back(menu: &MenuWindow) {
    let ui = menu.global::<Ui>();
    let chosen = STORE.with_borrow_mut(|store| {
        store.removing = false;
        store.chosen.take()
    });
    let Some(index) = chosen else {
        let last = ui.get_extra_apps().row_count() as i32 - 1;
        return navigation::go(&ui, Page::Apps, last.max(0));
    };
    draw(menu);
    navigation::go(&ui, Page::Store, index as i32);
}

pub fn activate(menu: &MenuWindow, id: i32) {
    let ui = menu.global::<Ui>();
    let chosen = STORE.with_borrow_mut(|store| {
        if store.chosen.is_none() && (0..store.offers.len() as i32).contains(&id) {
            store.chosen = Some(id as usize);
            return None;
        }
        let index = store.chosen?;
        let button = *store.buttons(index).get((id - BUTTONS) as usize)?;
        Some((index, button))
    });
    let Some((index, button)) = chosen else {
        return draw(menu);
    };
    match button {
        Button::Back => {
            let asked = STORE.with_borrow_mut(|store| std::mem::take(&mut store.removing));
            if !asked {
                return back(menu);
            }
            ui.set_focus_id(BUTTONS);
        }
        Button::Open => {
            let app = STORE.with_borrow(|store| installed(&store.offers[index].id));
            if let Some(app) = app {
                super::launch(menu, &app);
            }
        }
        Button::Remove => {
            STORE.with_borrow_mut(|store| store.removing = true);
            ui.set_focus_id(BUTTONS);
        }
        Button::Install => start(menu, index, Task::Install),
        Button::Update => start(menu, index, Task::Update),
        Button::RemoveNow => start(menu, index, Task::Remove),
        Button::Stop => {
            STORE.with_borrow(|store| store.job.iter().for_each(|job| job.stop.now()));
            if !real(menu) {
                return finish(menu, Err(Fault::Stopped));
            }
        }
    }
    draw(menu);
}

/// The preview and tests only show what would happen.
fn real(menu: &MenuWindow) -> bool {
    !cfg!(test) && !menu.global::<Ui>().get_demo()
}

fn start(menu: &MenuWindow, index: usize, task: Task) {
    let stop = Arc::new(Stop::default());
    let id = STORE.with_borrow_mut(|store| {
        store.removing = false;
        store.note = None;
        let offer = &store.offers[index];
        if let Some(needed) = (real(menu) && task == Task::Install)
            .then(|| flathub::lacking(offer))
            .flatten()
        {
            store.note = Some((index, full(offer, needed)));
            return None;
        }
        let id = offer.id.clone();
        store.job = Some(Job {
            index,
            task,
            percent: 0,
            stop: stop.clone(),
        });
        Some(id)
    });
    menu.global::<Ui>().set_focus_id(BUTTONS);
    let Some(id) = id.filter(|_| real(menu)) else {
        return;
    };
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        let mut last = 0;
        let done = flathub::work(
            Path::new(flathub::FLATPAK),
            task,
            &id,
            &stop,
            &mut |percent| {
                if percent > last {
                    last = percent;
                    let _ = weak.upgrade_in_event_loop(move |menu| step(&menu, percent));
                }
            },
        );
        let _ = weak.upgrade_in_event_loop(move |menu| finish(&menu, done));
    });
}

fn step(menu: &MenuWindow, percent: u8) {
    STORE.with_borrow_mut(|store| {
        if let Some(job) = &mut store.job {
            job.percent = percent;
        }
    });
    draw(menu);
}

fn full(offer: &Offer, needed: u64) -> String {
    let text = t("app.full").replace("{app}", &offer.name);
    text.replace("{size}", &flathub::size(needed))
}

fn finish(menu: &MenuWindow, done: Result<(), Fault>) {
    let message = STORE.with_borrow_mut(|store| {
        let job = store.job.take()?;
        let offer = &store.offers[job.index];
        let text = match done {
            Ok(()) if job.task == Task::Remove => t("app.removed").replace("{app}", &offer.name),
            Ok(()) => t("app.ready").replace("{app}", &offer.name),
            Err(Fault::Offline) => t("app.offline").into(),
            Err(Fault::Full) => full(offer, offer.download + offer.installed + offer.shared),
            Err(Fault::Stopped) => t("app.stopped").into(),
            Err(Fault::Other) => t("app.failed").replace("{app}", &offer.name),
        };
        store.note = Some((job.index, text.clone()));
        Some(text)
    });
    // The open question says it already.
    let apps = menu.global::<Apps>();
    let read = menu.global::<Ui>().get_page() == Page::Store && apps.get_chosen() >= 0;
    if let Some(message) = message.filter(|_| !read) {
        menu.set_message(message.into());
    }
    draw(menu);
    if real(menu) {
        super::refresh(menu);
    }
}
