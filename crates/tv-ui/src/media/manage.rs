//! What Files does with files: picks them, asks about them and shows the worker
//! that copies, moves or deletes them, see transfer.rs.
use super::transfer::{self, Choice, Done, Fault, Progress};
use super::video::{Control, Track};
use super::{FIRST_FILE, Location, Session, timestamp, usb};
use crate::i18n::t;
use crate::{Media, MenuWindow, Page, Ui};
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use std::{env, io, thread};

/// The focus id of a question's first answer.
pub const FIRST_ANSWER: i32 = 100;
/// The button for the copied items, or for the work that runs.
pub const PASTE: i32 = 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Copy,
    Move,
    Delete,
}

impl Work {
    fn title(self) -> &'static str {
        t(match self {
            Work::Copy => "transfer.copying",
            Work::Move => "transfer.moving",
            Work::Delete => "transfer.deleting",
        })
    }
}

/// Something of the same name is there already.
struct Clash {
    name: String,
    folder: bool,
    replaceable: bool,
    more: bool,
    /// The answer is for all others too.
    all: bool,
    /// Replace was chosen and has to be confirmed.
    sure: bool,
}

enum Report {
    Progress(f32, String),
    Clash(Clash),
    /// The result, and after a move that failed the items that are still there.
    End(Result<Done, Fault>, Vec<PathBuf>),
}

type Reply = Option<(Choice, bool)>;

/// The worker. One at a time is enough for a drive.
pub struct Job {
    work: Work,
    reports: Receiver<Report>,
    replies: Sender<Reply>,
    cancel: Arc<AtomicBool>,
    portion: f32,
    name: String,
    /// The worker waits for an answer to this.
    clash: Option<Clash>,
}

pub enum Question {
    Delete,
    Working,
    Clash,
    /// Go on with a video from where it was left.
    Resume(usize, f64),
    Subtitles(Vec<Track>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Close,
    Delete,
    Stop,
    Skip,
    Rename,
    Replace,
    /// Switches whether the answer is for all others too.
    All,
    /// Back from the confirmation to the choice.
    Return,
    CancelAll,
    Play(f64),
    Track(Option<i64>),
}

/// A question as the screen shows it.
struct View {
    title: String,
    text: String,
    answers: Vec<(Answer, String)>,
    /// The answer with a check mark.
    marked: Option<usize>,
    portion: Option<f32>,
}

/// What happened, for the message at the bottom of the screen.
fn outcome(work: Work, result: &Result<Done, Fault>) -> String {
    let (id, name) = match result {
        Ok(Done { left: 0, .. }) => ("transfer.done", ""),
        Ok(Done { left, .. }) => {
            return t("transfer.left").replace("{count}", &left.to_string());
        }
        Err(Fault::Cancelled) => ("fault.cancelled", ""),
        Err(Fault::Itself) => ("fault.itself", ""),
        Err(Fault::Fixed(name)) => ("fault.fixed", name.as_str()),
        Err(Fault::Full(name)) => ("fault.full", name.as_str()),
        Err(Fault::TooLarge(name)) => ("fault.large", name.as_str()),
        Err(Fault::Gone(name)) => ("fault.gone", name.as_str()),
        Err(Fault::Kept(name)) => ("fault.kept", name.as_str()),
        Err(Fault::Failed(name)) if work == Work::Delete => ("fault.delete", name.as_str()),
        Err(Fault::Failed(name)) => ("fault.failed", name.as_str()),
    };
    t(id).replace("{name}", name)
}

fn track_name(track: &Track, number: usize) -> String {
    let mut parts = vec![track.title.as_str(), track.language.as_str()];
    parts.retain(|part| !part.is_empty());
    if parts.is_empty() {
        return t("subtitles.track").replace("{number}", &number.to_string());
    }
    parts.join(" · ")
}

impl Clash {
    fn view(&self) -> View {
        let label = |answer, id: &str| (answer, t(id).to_owned());
        if self.sure {
            let text = t(match (self.all, self.folder) {
                (true, _) => "replace.all",
                (false, true) => "replace.folder",
                (false, false) => "replace.file",
            });
            return View {
                title: t("replace.title").replace("{name}", &self.name),
                text: text.into(),
                answers: vec![
                    label(Answer::Return, "back"),
                    label(Answer::Replace, "clash.replace"),
                ],
                marked: None,
                portion: None,
            };
        }
        let mut answers = vec![
            label(Answer::Skip, "clash.skip"),
            label(Answer::Rename, "clash.rename"),
        ];
        if self.replaceable {
            answers.push(label(Answer::Replace, "clash.replace"));
        }
        let all = answers.len();
        if self.more {
            answers.push(label(Answer::All, "clash.all"));
        }
        answers.push(label(Answer::CancelAll, "cancel"));
        View {
            title: t("clash.title").replace("{name}", &self.name),
            text: t("clash.hint").into(),
            answers,
            marked: self.all.then_some(all),
            portion: None,
        }
    }
}

/// Runs the work on a thread of its own.
fn start(work: Work, items: Vec<PathBuf>, target: PathBuf, fixed: Vec<PathBuf>) -> Job {
    let (send, reports) = mpsc::channel();
    let (replies, receive) = mpsc::channel::<Reply>();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    thread::spawn(move || {
        let mut shown: Option<Instant> = None;
        // Without a window that listens the work ends as a cancelled one.
        let mut step = |progress: &Progress| {
            let cancelled = || io::Error::from(ErrorKind::Interrupted);
            if stop.load(Ordering::Relaxed) {
                return Err(cancelled());
            }
            if shown.is_none_or(|at| at.elapsed() >= Duration::from_millis(100)) {
                shown = Some(Instant::now());
                let portion = progress.done as f32 / progress.total.max(1) as f32;
                let report = Report::Progress(portion, progress.name.to_owned());
                send.send(report).map_err(|_| cancelled())?;
            }
            Ok(())
        };
        let mut ask = |clash: &transfer::Clash| {
            let clash = Clash {
                name: clash.name.to_owned(),
                folder: clash.folder,
                replaceable: clash.replaceable,
                more: clash.more,
                all: false,
                sure: false,
            };
            send.send(Report::Clash(clash)).ok()?;
            receive.recv().ok()?
        };
        let result = if work == Work::Delete {
            transfer::delete(&items, &fixed, &mut step).map(|items| Done {
                items,
                ..Default::default()
            })
        } else {
            let moves = work == Work::Move;
            transfer::run(&items, &target, moves, &fixed, &mut ask, &mut step)
        };
        let mut left = items;
        left.retain(|item| {
            work == Work::Move && result.is_err() && item.symlink_metadata().is_ok()
        });
        let _ = send.send(Report::End(result, left));
    });
    Job {
        work,
        reports,
        replies,
        cancel,
        portion: 0.,
        name: String::new(),
        clash: None,
    }
}

fn listing(ui: &Ui) -> bool {
    matches!(ui.get_page(), Page::Files | Page::List)
}
