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
