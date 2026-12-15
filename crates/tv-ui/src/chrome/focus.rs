//! Install the built-in TV focus helper in Chrome's isolated script world.
//! The DevTools transport is a private pair of inherited pipes, never a TCP port.
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Write};
use std::os::{fd::AsRawFd, unix::process::CommandExt};
use std::process::{Child, Command};
use std::sync::mpsc;

pub(super) fn launch(command: &mut Command) -> io::Result<(Child, Pages)> {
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
        pending: None,
    };
    Ok((child, pages))
}

// DevTools window IDs differ from X11 IDs. Wait on the first page of a new
// browser window. Further tabs in an admitted window can run immediately.
pub(super) struct Pages {
    rx: mpsc::Receiver<Value>,
    writer: io::PipeWriter,
    id: u64,
    known: HashSet<i64>,
    pending: Option<(i64, Value)>,
}

impl Pages {
    fn send(&mut self, mut command: Value) -> io::Result<()> {
        self.id += 1;
        command["id"] = self.id.into();
        let mut bytes = serde_json::to_vec(&command)?;
        bytes.push(0);
        self.writer.write_all(&bytes)
    }

    pub fn start(&mut self) -> io::Result<()> {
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

    fn cancel(&mut self, session: &Value) -> io::Result<()> {
        // Release Chrome's paused opener only after cancelling the navigation.
        self.send(json!({"sessionId":session, "method":"Page.stopLoading"}))?;
        self.resume(session)
    }

    pub fn answer(&mut self, allow: bool) -> io::Result<()> {
        if let Some((id, session)) = self.pending.take() {
            if allow {
                self.known.insert(id);
            } else {
                return self.cancel(&session);
            }
            self.resume(&session)?;
        }
        Ok(())
    }

    pub fn poll(&mut self) -> io::Result<()> {
        while let Ok(message) = self.rx.try_recv() {
            let session = &message["sessionId"];
            if message["method"] == "Target.attachedToTarget" {
                let session = &message["params"]["sessionId"];
                if message["params"]["targetInfo"]["type"] == "page" {
                    self.send(json!({"sessionId":session, "method":"Browser.getWindowForTarget"}))?;
                } else {
                    self.resume(session)?;
                }
                self.send(json!({"sessionId":session, "method":"Page.enable"}))?;
                self.send(json!({
                    "sessionId":session,
                    "method":"Page.addScriptToEvaluateOnNewDocument",
                    "params":{"source":include_str!("focus.js"),"worldName":"PC TV focus","runImmediately":true}
                }))?;
                // The first page may already be loaded before the pipe connects.
                self.send(json!({"sessionId": session, "method":"Page.getFrameTree"}))?;
            } else if message["method"] == "Target.detachedFromTarget" {
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|(_, id)| id == &message["params"]["sessionId"])
                {
                    self.pending = None;
                }
            } else if let Some(win) = message["result"]["windowId"].as_i64() {
                if self.known.is_empty() || self.known.contains(&win) {
                    self.known.insert(win);
                    self.resume(session)?;
                } else if self.pending.is_none() {
                    self.pending = Some((win, session.clone()));
                } else {
                    self.cancel(session)?;
                }
            } else if let Some(frame) = message["result"]["frameTree"]["frame"]["id"].as_str() {
                self.send(
                    json!({"sessionId":session,"method":"Page.createIsolatedWorld",
                    "params":{"frameId":frame,"worldName":"PC TV focus"}}),
                )?;
            } else if let Some(context) = message["result"]["executionContextId"].as_u64() {
                self.send(json!({"sessionId":session,"method":"Runtime.evaluate",
                "params":{"contextId":context,"expression":include_str!("focus.js")}}))?;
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
