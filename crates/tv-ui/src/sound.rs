//! Sends the sound where the picture goes, to the TV over HDMI or to the
//! laptop's own outputs, or always to the output chosen in Settings → Sound.
//! PipeWire tells which outputs a computer has and which of them are plugged
//! in, so nothing here depends on the model.
use crate::indicators::{Change, send};
use outputs::{LAPTOP, Output, TV};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI8, Ordering};
use std::{thread, time::Duration};

mod engine;
mod outputs;
mod page;

pub use engine::{Choice, Sound};
pub use page::{CLICKS, INTRO, attach, choose, navigate};

/// The next thing to change, or nothing left.
#[derive(Debug, PartialEq)]
enum Step {
    Profile { card: u64, index: u64 },
    Sink(u64),
    Done,
}

/// The step towards an output. None while its sink is still to come.
fn step(output: &Output, default: Option<&str>) -> Option<Step> {
    if let Some((card, index)) = output.profile
        && !output.ready
    {
        return Some(Step::Profile { card, index });
    }
    let sink = output.sink.as_ref()?;
    if default == Some(&sink.name) {
        return Some(Step::Done);
    }
    Some(Step::Sink(sink.id))
}

/// The best output for the picture on the TV, or on the laptop. Bluetooth is
/// used only when it is chosen. The laptop's own output comes before USB, as
/// its card may still be on the profile of a TV just unplugged.
fn beside_picture(outputs: &[Output], tv: bool) -> Option<&Output> {
    let fits = |o: &&Output| o.profile.is_some() && (o.kind == TV) == tv;
    outputs
        .iter()
        .filter(fits)
        .max_by_key(|o| (o.kind == LAPTOP, o.rank, o.profile))
}

/// Where the picture is: 0 not known, 1 on the laptop, 2 on the TV.
static PICTURE: AtomicI8 = AtomicI8::new(0);

/// The picture has moved. `indicators` moves the sound on its own thread, also
/// later, as PipeWire may not run yet at the start and a TV tells about its
/// sound only after its picture.
pub fn follow(tv: bool) {
    PICTURE.store(1 + i8::from(tv), Ordering::Relaxed);
    send(Change::Look);
}

/// Has a look taken as soon as PipeWire changes a card or the sink in use, so
/// that the sound of a TV just unplugged is not heard from the laptop.
pub fn listen() {
    send(Change::Look);
    thread::spawn(|| {
        loop {
            // Into a pipe pw-dump would write only once much has gathered.
            let child = Command::new("stdbuf")
                .args(["-oL", "pw-dump", "--monitor"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(mut child) = child {
                // As bytes, as the name a TV or a headset gives can be broken text.
                let lines = child.stdout.take().map(|o| BufReader::new(o).split(b'\n'));
                for line in lines.into_iter().flatten().map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line);
                    // The own calls of wpctl show up as clients and do not count.
                    if ["Interface:Device", "Interface:Metadata"]
                        .iter()
                        .any(|kind| line.contains(kind))
                    {
                        send(Change::Look);
                        thread::sleep(Duration::from_millis(200));
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            }
            // PipeWire does not run yet, or not any more.
            thread::sleep(Duration::from_secs(2));
        }
    });
}

#[test]
fn sound_goes_to_the_tv_and_back() {
    use outputs::Dump;
    use serde_json::{Value, json};
    let step = |objects: &[Value], tv| {
        let dump = Dump::read(objects);
        step(beside_picture(&dump.outputs, tv)?, dump.default.as_deref())
    };
    let profile = |index: u64, name: &str, priority: u64, available: &str| json!({"index": index, "name": name, "priority": priority, "available": available});
    let card = |id: u64, now: u64, profiles: Vec<Value>| {
        json!({"id": id, "info": {"props": {"media.class": "Audio/Device"},
            "params": {"EnumProfile": profiles, "Profile": [{"index": now}]}}})
    };
    let sink = |id: u64, card: u64, name: &str| {
        json!({"id": id, "info": {"props":
            {"media.class": "Audio/Sink", "device.id": card, "node.name": name}}})
    };
    let default =
        |name: &str| json!({"metadata": [{"key": "default.audio.sink", "value": {"name": name}}]});
    // One card with the speakers and two HDMI ports, the second plugged in.
    let laptop = |now: u64, hdmi: &str| {
        card(
            50,
            now,
            vec![
                profile(0, "off", 0, "yes"),
                profile(
                    1,
                    "output:analog-stereo+input:analog-stereo",
                    6565,
                    "unknown",
                ),
                profile(2, "output:hdmi-stereo+input:analog-stereo", 5965, "no"),
                profile(3, "output:hdmi-stereo-extra1", 5700, hdmi),
                profile(4, "pro-audio", 1, "yes"),
            ],
        )
    };
    let speakers = sink(60, 50, "speakers");
    let start = [laptop(1, "yes"), speakers.clone(), default("speakers")];
    let to_tv = Step::Profile { card: 50, index: 3 };
    assert_eq!(step(&start, true), Some(to_tv));
    assert_eq!(step(&start, false), Some(Step::Done));
    let on_tv = [laptop(3, "yes"), sink(61, 50, "hdmi"), default("speakers")];
    assert_eq!(step(&on_tv, true), Some(Step::Sink(61)));
    let on_tv = [laptop(3, "yes"), sink(61, 50, "hdmi"), default("hdmi")];
    assert_eq!(step(&on_tv, true), Some(Step::Done));
    // Unplugged: back to the speakers, and nothing to send to the TV.
    let gone = [laptop(3, "no"), sink(61, 50, "hdmi"), default("hdmi")];
    let back = Step::Profile { card: 50, index: 1 };
    assert_eq!(step(&gone, false), Some(back));
    assert_eq!(step(&gone, true), None);
    // HDMI on a card of its own, already in that profile: only the default moves.
    let graphics = card(51, 1, vec![profile(1, "output:hdmi-stereo", 5900, "yes")]);
    let two = [
        laptop(1, "no"),
        graphics,
        speakers,
        sink(62, 51, "graphics"),
        default("speakers"),
    ];
    assert_eq!(step(&two, true), Some(Step::Sink(62)));
    assert_eq!(step(&two, false), Some(Step::Done));
    // PipeWire is not running yet.
    assert_eq!(step(&[], true), None);
}
