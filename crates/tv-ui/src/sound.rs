//! Sends the sound where the picture goes: to the TV over HDMI, or to the
//! laptop's own outputs. PipeWire tells which outputs a computer has and which
//! of them are plugged in, so nothing here depends on the model.
use serde_json::Value;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{thread, time::Duration};

/// The next thing to change, as arguments for `wpctl`, or nothing left.
#[derive(Debug, PartialEq)]
enum Step {
    Profile { card: u64, index: u64 },
    Sink(u64),
    Done,
}

fn id(value: &Value) -> Option<u64> {
    value.as_u64()
}

/// The step towards the TV, or away from it, in the objects `pw-dump` lists.
/// None while no such output is plugged in. HDMI counts only when PipeWire
/// knows that something is there, other outputs unless it knows the opposite.
fn step(objects: &[Value], tv: bool) -> Option<Step> {
    let class = |o: &&Value, name| o["info"]["props"]["media.class"] == name;
    let profiles = |card: &Value| {
        let params = &card["info"]["params"];
        let list = params["EnumProfile"].as_array().cloned();
        (list.unwrap_or_default(), id(&params["Profile"][0]["index"]))
    };
    let usable = |profile: &Value| {
        let name = profile["name"].as_str().unwrap_or_default();
        let available = &profile["available"];
        name.starts_with("output:")
            && name.contains("hdmi") == tv
            && if tv {
                available == "yes"
            } else {
                available != "no"
            }
    };
    let (_, card, index, now) = objects
        .iter()
        .filter(|o| class(o, "Audio/Device"))
        .filter_map(|card| {
            let (list, now) = profiles(card);
            let best = list
                .iter()
                .filter(|p| usable(p))
                .max_by_key(|p| id(&p["priority"]))?;
            Some((
                id(&best["priority"])?,
                id(&card["id"])?,
                id(&best["index"])?,
                now,
            ))
        })
        .max()?;
    if now != Some(index) {
        return Some(Step::Profile { card, index });
    }
    let sink = objects
        .iter()
        .filter(|o| class(o, "Audio/Sink"))
        .find(|o| id(&o["info"]["props"]["device.id"]) == Some(card))?;
    let default = objects
        .iter()
        .filter_map(|o| o["metadata"].as_array())
        .flatten()
        .find(|entry| entry["key"] == "default.audio.sink")
        .map(|entry| &entry["value"]["name"]);
    if default == Some(&sink["info"]["props"]["node.name"]) {
        return Some(Step::Done);
    }
    Some(Step::Sink(id(&sink["id"])?))
}

fn wpctl(args: &[&str]) {
    let done = Command::new("wpctl").args(args).status();
    if !done.is_ok_and(|status| status.success()) {
        eprintln!("PC TV could not change the sound output: wpctl {args:?}");
    }
}

/// Moves the sound on another thread, one step a second. At the start PipeWire
/// may not run yet, and a TV tells about its sound only after its picture. A
/// computer without such an output keeps what it has.
// ponytail: a monitor that claims to have speakers gets the sound too. The
// choice belongs to Settings → Sound once that is real, see #13.
pub fn follow(tv: bool) {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let turn = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    thread::spawn(move || {
        for _ in 0..20 {
            // The picture has moved again meanwhile.
            if LAST.load(Ordering::Relaxed) != turn {
                return;
            }
            let dump = Command::new("pw-dump").stderr(Stdio::null()).output();
            let objects: Vec<Value> = dump
                .ok()
                .and_then(|dump| serde_json::from_slice(&dump.stdout).ok())
                .unwrap_or_default();
            match step(&objects, tv) {
                Some(Step::Done) => return,
                Some(Step::Profile { card, index }) => {
                    wpctl(&["set-profile", &card.to_string(), &index.to_string()]);
                }
                Some(Step::Sink(sink)) => {
                    let sink = sink.to_string();
                    // The TV has its own volume. PipeWire starts at 40 %.
                    if tv {
                        wpctl(&["set-volume", &sink, "1"]);
                        wpctl(&["set-mute", &sink, "0"]);
                    }
                    wpctl(&["set-default", &sink]);
                }
                None => {}
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
}

#[test]
fn sound_goes_to_the_tv_and_back() {
    use serde_json::json;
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
