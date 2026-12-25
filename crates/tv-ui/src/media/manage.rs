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

/// A long name without its middle, so that the text around it fits. The end
/// tells files such as those of a camera apart.
fn short(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= 28 {
        return name.to_owned();
    }
    let end: String = letters[letters.len() - 11..].iter().collect();
    let start: String = letters[..16].iter().collect();
    format!("{start}…{end}")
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
    t(id).replace("{name}", &short(name))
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
                title: t("replace.title").replace("{name}", &short(&self.name)),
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
            title: t("clash.title").replace("{name}", &short(&self.name)),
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

impl Session {
    fn view(&self) -> Option<View> {
        let label = |answer, id: &str| (answer, t(id).to_owned());
        let view = |title: &str, text: String, answers| View {
            title: t(title).into(),
            text,
            answers,
            marked: None,
            portion: None,
        };
        Some(match self.question.as_ref()? {
            Question::Delete => {
                let items = self.picked_paths();
                let what = match items.as_slice() {
                    [item] => item
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                    _ => format!("{}{}", t("files.picked"), items.len()),
                };
                let answers = vec![
                    label(Answer::Close, "cancel"),
                    label(Answer::Delete, "delete"),
                ];
                view(
                    "delete.title",
                    format!("{what}\n{}", t("delete.hint")),
                    answers,
                )
            }
            Question::Working => {
                let job = self.job.as_ref()?;
                View {
                    title: job.work.title().into(),
                    text: job.name.clone(),
                    answers: vec![
                        label(Answer::Close, "transfer.hide"),
                        label(Answer::Stop, "cancel"),
                    ],
                    marked: None,
                    portion: Some(job.portion),
                }
            }
            Question::Clash => self.job.as_ref()?.clash.as_ref()?.view(),
            Question::Resume(_, from) => {
                let resume = t("video.resume").replace("{time}", &timestamp(*from));
                let answers = vec![
                    (Answer::Play(*from), resume),
                    label(Answer::Play(0.), "video.restart"),
                ];
                let entry = self.entries.get(self.location.index);
                let name = entry.map_or_else(String::new, |entry| entry.name.clone());
                view("video.resume.title", name, answers)
            }
            Question::Subtitles(tracks) => {
                let mut answers = vec![label(Answer::Track(None), "subtitles.off")];
                answers.extend(tracks.iter().enumerate().map(|(index, track)| {
                    (Answer::Track(Some(track.id)), track_name(track, index + 1))
                }));
                let shown = tracks.iter().position(|track| track.shown);
                View {
                    marked: Some(shown.map_or(0, |index| index + 1)),
                    ..view("subtitles", String::new(), answers)
                }
            }
        })
    }

    /// Shows the question with the focus on one of its answers, or none.
    fn show_question(&self, window: &MenuWindow, answer: usize) {
        let media = window.global::<Media>();
        let Some(view) = self.view() else {
            return media.set_ask("".into());
        };
        let answers: Vec<SharedString> = view.answers.iter().map(|(_, text)| text.into()).collect();
        media.set_ask(view.title.into());
        media.set_ask_text(view.text.into());
        media.set_answers(ModelRc::from(answers.as_slice()));
        media.set_marked(view.marked.map_or(-1, |index| index as i32));
        media.set_portion(view.portion.unwrap_or(-1.));
        let last = answers.len().saturating_sub(1);
        window
            .global::<Ui>()
            .set_focus_id(FIRST_ANSWER + answer.min(last) as i32);
    }

    pub(super) fn ask(&mut self, window: &MenuWindow, question: Question) {
        if self.question.is_none() {
            self.asked_at = window.global::<Ui>().get_focus_id();
        }
        self.question = Some(question);
        let marked = self.view().and_then(|view| view.marked);
        self.show_question(window, marked.unwrap_or(0));
    }

    pub(super) fn close_question(&mut self, window: &MenuWindow) {
        if self.question.take().is_some() {
            window.global::<Media>().set_ask("".into());
            window.global::<Ui>().set_focus_id(self.asked_at);
        }
    }
}

impl Session {
    pub(super) fn answer(&mut self, window: &MenuWindow, id: i32) {
        let index = (id - FIRST_ANSWER).max(0) as usize;
        let answers = self.view().map(|view| view.answers).unwrap_or_default();
        if let Some(&(answer, _)) = answers.get(index).filter(|_| id >= FIRST_ANSWER) {
            self.act(window, answer, index);
        }
    }

    fn act(&mut self, window: &MenuWindow, answer: Answer, index: usize) {
        let all = |session: &Self| {
            let clash = session.job.as_ref().and_then(|job| job.clash.as_ref());
            clash.is_some_and(|clash| clash.all)
        };
        let clash = self.job.as_mut().and_then(|job| job.clash.as_mut());
        match answer {
            Answer::Close => self.close_question(window),
            Answer::Delete => {
                self.close_question(window);
                let items = self.picked_paths();
                self.pick(window, false);
                // The column with Delete is gone, the places are there again.
                window.global::<Ui>().set_focus_id(self.first());
                self.work(window, Work::Delete, items);
            }
            Answer::Stop => {
                if let Some(job) = &self.job {
                    job.cancel.store(true, Ordering::Relaxed);
                }
                self.close_question(window);
            }
            Answer::Skip => self.reply(window, Some((Choice::Skip, all(self)))),
            Answer::Rename => self.reply(window, Some((Choice::Rename, all(self)))),
            Answer::Replace => match clash {
                Some(clash) if !clash.sure => {
                    clash.sure = true;
                    self.show_question(window, 0);
                }
                _ => self.reply(window, Some((Choice::Replace, all(self)))),
            },
            Answer::All => {
                if let Some(clash) = clash {
                    clash.all = !clash.all;
                }
                self.show_question(window, index);
            }
            Answer::Return => {
                if let Some(clash) = clash {
                    clash.sure = false;
                }
                self.show_question(window, 0);
            }
            Answer::CancelAll => self.reply(window, None),
            Answer::Play(from) => {
                if let Some(Question::Resume(index, _)) = self.question {
                    self.close_question(window);
                    self.play(window, index, from);
                }
            }
            Answer::Track(id) => {
                self.send(Control::Subtitle(id));
                self.close_question(window);
            }
        }
    }

    fn reply(&mut self, window: &MenuWindow, reply: Reply) {
        if let Some(job) = &mut self.job {
            job.clash = None;
            let _ = job.replies.send(reply);
            window.global::<Media>().set_busy(true);
        }
        self.close_question(window);
    }

    /// The keys while a question is shown. Back never does more than Cancel.
    pub(super) fn question_key(&mut self, window: &MenuWindow, dy: i32, ok: bool, back: bool) {
        let ui = window.global::<Ui>();
        let id = ui.get_focus_id();
        if ok {
            self.answer(window, id);
        } else if back {
            let answers = self.view().map(|view| view.answers).unwrap_or_default();
            let leaves = |answer: &Answer| matches!(answer, Answer::Return | Answer::CancelAll);
            let answer = answers.iter().map(|(answer, _)| *answer).find(leaves);
            self.act(window, answer.unwrap_or(Answer::Close), 0);
        } else if dy != 0 {
            let count = window.global::<Media>().get_answers().row_count() as i32;
            ui.set_focus_id((id + dy).clamp(FIRST_ANSWER, FIRST_ANSWER + count - 1));
        }
    }

    fn picked_paths(&self) -> Vec<PathBuf> {
        let entries = self
            .picked
            .iter()
            .filter_map(|&index| self.entries.get(index));
        entries.map(|entry| entry.path.clone()).collect()
    }

    /// Starts or ends picking files with OK.
    pub(super) fn pick(&mut self, window: &MenuWindow, on: bool) {
        self.picked.clear();
        window.global::<Media>().set_selecting(on);
        self.show_picked(window);
    }

    fn show_picked(&self, window: &MenuWindow) {
        let media = window.global::<Media>();
        media.set_picked(self.picked.len() as i32);
        let rows = media.get_files();
        for (row, mut item) in rows.iter().enumerate() {
            let picked = self.picked.contains(&(media.get_offset() as usize + row));
            if item.picked != picked {
                item.picked = picked;
                rows.set_row_data(row, item);
            }
        }
    }

    pub(super) fn toggle(&mut self, window: &MenuWindow, index: usize) {
        if index < self.entries.len() && !self.picked.remove(&index) {
            self.picked.insert(index);
        }
        self.show_picked(window);
    }

    /// The column beside the files while they are picked: all, copy, cut,
    /// delete and cancel.
    pub(super) fn picked_action(&mut self, window: &MenuWindow, id: i32) {
        let ui = window.global::<Ui>();
        match id {
            0 => {
                let all = 0..self.entries.len();
                let every = self.picked.len() == all.len();
                self.picked = if every {
                    Default::default()
                } else {
                    all.collect()
                };
                self.show_picked(window);
            }
            1..=3 if self.picked.is_empty() => window.set_message(t("files.none").into()),
            2 | 3 if usb::read_only(&self.location.path) => {
                window.set_message(t("fault.readonly").into());
            }
            1 | 2 => {
                self.clipboard = (self.picked_paths(), id == 2);
                self.pick(window, false);
                self.show_clipboard(window);
                ui.set_focus_id(PASTE);
                window.set_message(t("files.ready").into());
            }
            3 => self.ask(window, Question::Delete),
            4 => {
                self.pick(window, false);
                ui.set_focus_id(self.first());
            }
            _ => {}
        }
    }

    fn show_clipboard(&self, window: &MenuWindow) {
        let count = self.clipboard.0.len() as i32;
        window.global::<Media>().set_clipboard(count);
    }

    /// Pastes the copied items into this folder, or shows the work that runs.
    pub(super) fn paste(&mut self, window: &MenuWindow) {
        let (items, moves) = self.clipboard.clone();
        if self.job.is_some() {
            self.ask(window, Question::Working);
        } else if usb::read_only(&self.location.path) {
            window.set_message(t("fault.readonly").into());
        } else if !items.is_empty() {
            let work = if moves { Work::Move } else { Work::Copy };
            // What was cut goes with the work, so that it is not pasted twice.
            if moves {
                self.clipboard.0.clear();
                self.show_clipboard(window);
            }
            self.work(window, work, items);
        }
    }

    /// The folders that have to stay for PC TV to work as before.
    fn fixed(&self) -> Vec<PathBuf> {
        let mut fixed: Vec<_> = self.places.iter().map(|(_, path)| path.clone()).collect();
        if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
            // The session does not start without its settings.
            fixed.push(home.join("pctv.env"));
            fixed.push(home);
        }
        fixed
    }

    fn work(&mut self, window: &MenuWindow, work: Work, items: Vec<PathBuf>) {
        if self.job.is_some() {
            return window.set_message(t("transfer.one").into());
        }
        let target = self.location.path.clone();
        self.job = Some(start(work, items, target, self.fixed()));
        let media = window.global::<Media>();
        media.set_busy(true);
        media.set_task(work.title().into());
        self.ask(window, Question::Working);
    }

    /// Takes what the worker reports. It goes on while other pages are open.
    pub(super) fn tick_job(&mut self, window: &MenuWindow) {
        let ui = window.global::<Ui>();
        let media = window.global::<Media>();
        let mut end = None;
        while let Some(job) = &mut self.job
            && end.is_none()
        {
            match job.reports.try_recv() {
                Ok(Report::Progress(portion, name)) => {
                    (job.portion, job.name) = (portion, name);
                    let percent = (portion * 100.) as i32;
                    media.set_task(format!("{} {percent} %", job.work.title()).into());
                    if matches!(self.question, Some(Question::Working)) {
                        media.set_portion(portion);
                        media.set_ask_text(job.name.as_str().into());
                    }
                }
                Ok(Report::Clash(clash)) => {
                    job.clash = Some(clash);
                    // Nothing is written until the answer, so PC TV may sleep.
                    media.set_busy(false);
                    if !listing(&ui) {
                        window.set_message(t("transfer.asks").into());
                    }
                }
                Ok(Report::End(result, left)) => end = Some((result, left)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    end = Some((Err(Fault::Failed(job.name.clone())), Vec::new()));
                }
            }
        }
        if let Some((result, left)) = end
            && let Some(job) = self.job.take()
        {
            media.set_task("".into());
            media.set_busy(false);
            if matches!(self.question, Some(Question::Working | Question::Clash)) {
                self.close_question(window);
            }
            // Unless something else was copied or cut meanwhile.
            if job.work == Work::Move && self.clipboard.0.is_empty() {
                self.clipboard = (left, true);
                self.show_clipboard(window);
            }
            window.set_message(outcome(job.work, &result).into());
            self.stale = true;
        }
        let waits = self.job.as_ref().is_some_and(|job| job.clash.is_some());
        if waits && listing(&ui) && matches!(self.question, None | Some(Question::Working)) {
            self.ask(window, Question::Clash);
        }
        // A video on a drive that is gone ends by itself first.
        let browsing = listing(&ui) || ui.get_page() == Page::Photos;
        if browsing && self.drives != usb::changes() {
            self.show_places(window);
            // The folder of an unplugged drive can stay for a while. One of a
            // partition is not there before it is open.
            let before = media.get_ejectable();
            let now = ejectable(&self.location.path);
            media.set_ejectable(now);
            let path = &self.location.path;
            if before && !now || !path.exists() && !usb::read_only(path) {
                self.leave_drive(window);
            }
        }
        let free = self.question.is_none() && !media.get_selecting();
        if self.stale && free && listing(&ui) {
            self.refresh(window);
        }
    }

    /// Reads the folder again. The focus stays where it is.
    fn refresh(&mut self, window: &MenuWindow) {
        let id = window.global::<Ui>().get_focus_id();
        let offset = window.global::<Media>().get_offset();
        let index = if (FIRST_FILE..FIRST_ANSWER).contains(&id) {
            (offset + id - FIRST_FILE) as usize
        } else {
            self.location.index
        };
        let path = self.location.path.clone();
        let place = self.location.place;
        self.browse(window, Location { path, place, index }, false);
        self.keep = (id < FIRST_FILE && id != PASTE).then_some(id);
    }

    /// Goes to the home folder from a drive that is not there any more.
    fn leave_drive(&mut self, window: &MenuWindow) {
        self.stop(window);
        self.history.clear();
        if let Some((_, home)) = self.places.get(4) {
            let path = home.clone();
            let next = Location {
                path,
                place: 4,
                index: 0,
            };
            self.browse(window, next, false);
        }
    }

    pub(super) fn eject(&mut self, window: &MenuWindow) {
        if self.job.is_some() {
            return window.set_message(t("transfer.one").into());
        }
        let Some(root) = usb::root(&self.location.path) else {
            return;
        };
        self.close_below(window, &root);
        self.leave_drive(window);
        usb::eject(window, &root);
    }
}

/// Whether Eject belongs beside the name of this folder.
pub(super) fn ejectable(path: &Path) -> bool {
    usb::root(path).is_some()
}

#[test]
fn a_long_name_keeps_its_start_and_end() {
    assert_eq!(short("Dovolená 2024.jpg"), "Dovolená 2024.jpg");
    let long = "Dovolená na horách, celý film 2024-02.mkv";
    assert_eq!(short(long), "Dovolená na horá…2024-02.mkv");
}
