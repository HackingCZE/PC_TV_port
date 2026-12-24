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
