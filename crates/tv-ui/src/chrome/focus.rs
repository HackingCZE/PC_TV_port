//! Gate newly created pages and install TV focus in Chrome's isolated script world.
//! The DevTools transport is a private pair of inherited pipes, never a TCP port.
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Write};
use std::os::{fd::AsRawFd, unix::process::CommandExt};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const SCRIPT: &str = concat!(include_str!("focus.js"), "\n", include_str!("player.js"));
/// For the page's own world, as only that one reaches YouTube's player.
const YOUTUBE: &str = include_str!("youtube.js");

/// `quiet` lists the addresses of favorites that asked for no focus ring.
pub(super) fn launch(command: &mut Command, quiet: &[String]) -> io::Result<(Child, Pages)> {
    let (to_chrome, writer) = io::pipe()?;
    let (reader, from_chrome) = io::pipe()?;
    // Raise both sources above Chrome's destination descriptors before dup2.
    let input = rustix::io::fcntl_dupfd_cloexec(&to_chrome, 5)?;
    let output = rustix::io::fcntl_dupfd_cloexec(&from_chrome, 5)?;
    command.arg("--remote-debugging-pipe");
    // SAFETY: descriptors live through spawn. Only async-signal-safe dup2 and
    // errno access run between fork and exec.
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(input.as_raw_fd(), 3) < 0 || libc::dup2(output.as_raw_fd(), 4) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for bytes in BufReader::new(reader).split(0) {
            let Ok(bytes) = bytes else {
                break;
            };
            let Ok(message) = serde_json::from_slice(&bytes) else {
                break;
            };
            if tx.send(message).is_err() {
                break;
            }
        }
    });
    let pages = Pages {
        rx,
        writer,
        id: 0,
        known: HashSet::new(),
        own: HashSet::new(),
        checking: HashMap::new(),
        pending: None,
        hidden_controls: None,
        script: format!(
            "globalThis.pcTvRingOff = {};\n{SCRIPT}",
            serde_json::to_string(quiet)?
        ),
        playback: None,
        downloads: HashSet::new(),
    };
    Ok((child, pages))
}

struct Target {
    session: Value,
    id: Value,
    /// Opened from within a page, by its script or by a click on a link.
    popup: bool,
}

struct Pending {
    target: Target,
    window: i64,
    tab: bool,
    ticket: u64,
    since: Instant,
}

pub(super) struct Pages {
    rx: mpsc::Receiver<Value>,
    writer: io::PipeWriter,
    id: u64,
    known: HashSet<i64>,
    /// Tabs that `open` made. The user chose them, so they need no question.
    own: HashSet<String>,
    checking: HashMap<u64, Target>,
    pending: Option<Pending>,
    hidden_controls: Option<Instant>,
    script: String,
    playback: Option<Instant>,
    downloads: HashSet<String>,
}

impl Pages {
    fn send(&mut self, mut command: Value) -> io::Result<()> {
        self.id += 1;
        command["id"] = self.id.into();
        let mut bytes = serde_json::to_vec(&command)?;
        bytes.push(0);
        self.writer.write_all(&bytes)
    }

    pub fn open(&mut self, url: &str) -> io::Result<()> {
        self.send(json!({"method":"Target.createTarget","params":{"url":url}}))
    }

    pub fn downloading(&self) -> bool {
        !self.downloads.is_empty()
    }

    pub fn start(&mut self) -> io::Result<()> {
        // Chrome keeps its own way of downloading and only reports it.
        self.send(json!({
            "method": "Browser.setDownloadBehavior",
            "params": {"behavior":"default", "eventsEnabled":true}
        }))?;
        self.send(json!({
            "method": "Target.setAutoAttach",
            "params": {"autoAttach":true, "flatten":true, "waitForDebuggerOnStart":true,
                       "filter":[{"type":"page"},{"type":"iframe"}]}
        }))
    }

    fn resume(&mut self, session: &Value) -> io::Result<()> {
        self.send(json!({"sessionId":session, "method":"Runtime.runIfWaitingForDebugger"}))
    }

    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// `alone` when no new window waits either. The page is then a tab too, in
    /// a window that began with a moved tab and so was never seen here.
    pub fn tab(&mut self, alone: bool) -> Option<u64> {
        let page = self.pending.as_mut()?;
        page.tab |= alone && page.since.elapsed() >= Duration::from_secs(1);
        page.tab.then_some(page.ticket)
    }

    pub fn checking(&self) -> bool {
        !self.checking.is_empty()
    }

    fn cancel(&mut self, target: &Target) -> io::Result<()> {
        self.send(json!({"sessionId":target.session, "method":"Page.stopLoading"}))?;
        // Close the paused target by ID before resuming the opener. Reversing
        // this order can send the request even after a user rejects the tab.
        self.send(json!({"method":"Target.closeTarget", "params":{"targetId":target.id}}))?;
        // window.open can leave the opener paused until we release the child.
        self.resume(&target.session)
    }

    pub fn answer(&mut self, allow: bool) -> io::Result<()> {
        if let Some(page) = self.pending.take() {
            if !allow {
                return self.cancel(&page.target);
            }
            self.known.insert(page.window);
            self.resume(&page.target.session)?;
        }
        Ok(())
    }

    fn check(&mut self, target: Target, ticket: u64, window: Option<i64>) -> io::Result<()> {
        let Some(window) = window else {
            return self.cancel(&target);
        };
        let own = target.id.as_str().is_some_and(|id| self.own.remove(id));
        if self.known.is_empty() || own || !target.popup {
            self.known.insert(window);
            self.resume(&target.session)
        } else if self.pending.is_some() {
            self.cancel(&target)
        } else {
            self.pending = Some(Pending {
                target,
                window,
                tab: self.known.contains(&window),
                ticket,
                since: Instant::now(),
            });
            Ok(())
        }
    }

    // A destroyed iframe cannot send its final visibility event.
    pub fn playing(&self) -> bool {
        self.playback
            .is_some_and(|last| last.elapsed() < Duration::from_secs(3))
    }

    pub fn controls_hidden(&self) -> bool {
        self.hidden_controls
            .is_some_and(|last| last.elapsed() < Duration::from_secs(2))
    }

    pub fn poll(&mut self) -> io::Result<()> {
        while let Ok(message) = self.rx.try_recv() {
            let session = &message["sessionId"];
            if let Some(ticket) = message["id"].as_u64()
                && let Some(target) = self.checking.remove(&ticket)
            {
                self.check(target, ticket, message["result"]["windowId"].as_i64())?;
                continue;
            }
            if message["method"] == "Runtime.bindingCalled"
                && message["params"]["name"] == "pcTvControls"
            {
                if message["params"]["payload"] == "field" {
                    super::FIELD_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    continue;
                }
                if message["params"]["payload"] == "playing" {
                    self.playback = Some(Instant::now());
                    continue;
                }
                self.hidden_controls =
                    (message["params"]["payload"] == "hidden").then(Instant::now);
            } else if message["method"] == "Browser.downloadProgress" {
                let id = message["params"]["guid"].as_str().unwrap_or_default();
                if message["params"]["state"] == "inProgress" {
                    self.downloads.insert(id.into());
                } else {
                    self.downloads.remove(id);
                }
            } else if message["method"] == "Target.attachedToTarget" {
                let session = &message["params"]["sessionId"];
                let info = &message["params"]["targetInfo"];
                if info["type"] == "page" {
                    // Every popup has an opener, also with rel=noopener. A middle
                    // click has none, and a script can fake one, but its tab starts
                    // without an address. What Chrome opens by itself has one: a
                    // restored tab, its own menus and pages, or another program.
                    let popup = !info["openerId"].is_null() || info["url"] == "";
                    self.send(json!({"sessionId":session, "method":"Browser.getWindowForTarget"}))?;
                    self.checking.insert(
                        self.id,
                        Target {
                            session: session.clone(),
                            id: info["targetId"].clone(),
                            popup,
                        },
                    );
                } else {
                    self.resume(session)?;
                }
                self.send(json!({"sessionId":session, "method":"Page.enable"}))?;
                self.send(json!({"sessionId":session, "method":"Runtime.enable"}))?;
                self.send(json!({"sessionId":session, "method":"Runtime.addBinding",
                    "params":{"name":"pcTvControls","executionContextName":"PC TV focus"}}))?;
                self.send(json!({
                    "sessionId":session,
                    "method":"Page.addScriptToEvaluateOnNewDocument",
                    "params":{"source":self.script,"worldName":"PC TV focus","runImmediately":true}
                }))?;
                self.send(json!({
                    "sessionId":session,
                    "method":"Page.addScriptToEvaluateOnNewDocument",
                    "params":{"source":YOUTUBE,"runImmediately":true}
                }))?;
                // The first page may already be loaded before the pipe connects.
                self.send(json!({"sessionId": session, "method":"Page.getFrameTree"}))?;
            } else if message["method"] == "Target.detachedFromTarget" {
                let detached = &message["params"]["sessionId"];
                self.checking.retain(|_, t| t.session != *detached);
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.target.session == *detached)
                {
                    self.pending = None;
                }
            } else if let Some(id) = message["result"]["targetId"].as_str() {
                // Only Target.createTarget answers with one, and Chrome does so
                // before it says which window the tab is in.
                self.own.insert(id.into());
            } else if let Some(frame) = message["result"]["frameTree"]["frame"]["id"].as_str() {
                self.send(
                    json!({"sessionId":session,"method":"Page.createIsolatedWorld",
                    "params":{"frameId":frame,"worldName":"PC TV focus"}}),
                )?;
            } else if let Some(context) = message["result"]["executionContextId"].as_u64() {
                self.send(json!({"sessionId":session,"method":"Runtime.evaluate",
                "params":{"contextId":context,"expression":self.script}}))?;
            } else if let Some(error) =
                message["result"]["exceptionDetails"]["exception"]["description"].as_str()
            {
                eprintln!("Zvýraznění: {error}");
            } else if let Some(reason) = message["error"]["message"].as_str() {
                eprintln!("Zvýraznění v Chromu: {reason}");
            }
        }
        Ok(())
    }
}

#[test]
fn only_tabs_that_the_menu_did_not_open_ask() {
    let (tx, rx) = mpsc::channel();
    let (mut reader, writer) = io::pipe().unwrap();
    let mut pages = Pages {
        rx,
        writer,
        id: 0,
        known: HashSet::new(),
        own: HashSet::new(),
        checking: HashMap::new(),
        pending: None,
        hidden_controls: None,
        script: String::new(),
        playback: None,
        downloads: HashSet::new(),
    };
    // Whether a new tab waits for the user's answer.
    let arrives = |pages: &mut Pages, id: &str, own: bool, window: i64, mut info: Value| {
        info["type"] = "page".into();
        info["targetId"] = id.into();
        tx.send(json!({"method":"Target.attachedToTarget",
            "params":{"sessionId":id, "targetInfo":info}}))
            .unwrap();
        if own {
            tx.send(json!({"id":0, "result":{"targetId":id}})).unwrap();
        }
        pages.poll().unwrap();
        let ticket = *pages.checking.keys().next().unwrap();
        tx.send(json!({"id":ticket, "result":{"windowId":window}}))
            .unwrap();
        pages.poll().unwrap();
        pages.waiting()
    };
    let popup = || json!({"url":"", "openerId":"start page"});
    let mut asks = |id, own, info| {
        let asks = arrives(&mut pages, id, own, 1, info);
        pages.answer(false).unwrap();
        asks
    };
    assert!(!asks("start page", false, popup()));
    assert!(!asks("favorite", true, popup()));
    assert!(asks("popup", false, popup()));
    assert!(!asks("another favorite", true, popup()));
    assert!(asks("middle click", false, json!({"url":""})));
    // Chrome restores its tabs all at once, here while a popup waits.
    let page = || json!({"url":"https://example.org/"});
    assert!(!asks("restored", false, page()));
    arrives(&mut pages, "last popup", false, 1, popup());
    for (id, window) in [("restored 2", 1), ("restored 3", 2), ("restored 4", 2)] {
        assert!(arrives(&mut pages, id, false, window, page()));
        assert_eq!(pages.pending.as_ref().unwrap().target.id, "last popup");
    }
    arrives(&mut pages, "one too many", false, 1, popup());
    // A window that began with a moved tab. Its popup is asked about as a tab
    // unless a new window follows.
    pages.answer(true).unwrap();
    arrives(&mut pages, "moved", false, 3, popup());
    assert_eq!(pages.tab(true), None);
    pages.pending.as_mut().unwrap().since = Instant::now() - Duration::from_secs(1);
    assert_eq!(pages.tab(false), None);
    assert!(pages.tab(true).is_some());
    pages.answer(false).unwrap();
    drop(pages);
    let mut sent = String::new();
    io::Read::read_to_string(&mut reader, &mut sent).unwrap();
    let closed: Vec<Value> = sent
        .split_terminator('\0')
        .map(|command| serde_json::from_str(command).unwrap())
        .filter(|command: &Value| command["method"] == "Target.closeTarget")
        .map(|command| command["params"]["targetId"].clone())
        .collect();
    assert_eq!(closed, ["popup", "middle click", "one too many", "moved"]);
}
