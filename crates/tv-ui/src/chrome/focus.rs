//! Install the built-in TV focus helper in Chrome's isolated script world.
//! The DevTools transport is a private pair of inherited pipes, never a TCP port.
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::{fd::AsRawFd, unix::process::CommandExt};
use std::process::{Child, Command};

pub(super) fn launch(command: &mut Command) -> io::Result<Child> {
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
    std::thread::spawn(move || {
        if let Err(e) = install(reader, writer) {
            eprintln!("Zvýraznění v Chromu: {e}");
        }
    });
    Ok(child)
}

fn install(reader: io::PipeReader, mut writer: io::PipeWriter) -> io::Result<()> {
    let mut id = 0u64;
    let mut send = |mut command: Value| -> io::Result<()> {
        id += 1;
        command["id"] = id.into();
        let mut bytes = serde_json::to_vec(&command)?;
        bytes.push(0);
        writer.write_all(&bytes)
    };
    send(json!({
        "method": "Target.setAutoAttach",
        "params": {"autoAttach":true, "flatten":true, "waitForDebuggerOnStart":false,
                   "filter":[{"type":"page"},{"type":"iframe"}]}
    }))?;
    for bytes in BufReader::new(reader).split(0) {
        let message: Value = serde_json::from_slice(&bytes?)?;
        let session = &message["sessionId"];
        if message["method"] == "Target.attachedToTarget" {
            let session = &message["params"]["sessionId"];
            // Chrome can pause the opener for a popup even with waitForDebuggerOnStart=false.
            send(json!({"sessionId":session, "method":"Runtime.runIfWaitingForDebugger"}))?;
            send(json!({"sessionId":session, "method":"Page.enable"}))?;
            send(json!({
                "sessionId":session,
                "method":"Page.addScriptToEvaluateOnNewDocument",
                "params":{"source":include_str!("focus.js"),"worldName":"PC TV focus","runImmediately":true}
            }))?;
            // The first page may already be loaded before the pipe connects.
            send(json!({"sessionId": session, "method":"Page.getFrameTree"}))?;
        } else if let Some(frame) = message["result"]["frameTree"]["frame"]["id"].as_str() {
            send(
                json!({"sessionId":session,"method":"Page.createIsolatedWorld",
                    "params":{"frameId":frame,"worldName":"PC TV focus"}}),
            )?;
        } else if let Some(context) = message["result"]["executionContextId"].as_u64() {
            send(json!({"sessionId":session,"method":"Runtime.evaluate",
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
