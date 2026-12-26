//! The sound outputs of this computer, read from what `pw-dump` prints. A card
//! can have several, such as the laptop's speakers and two HDMI ports, and only
//! those of its profile in use have a sink that sound can go to.
use serde_json::Value;

/// What an output is, as `SoundOutput.kind` numbers it.
pub const TV: i32 = 0;
pub const LAPTOP: i32 = 1;
/// Bluetooth or USB, shown under its own name.
pub const OTHER: i32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Sink {
    pub id: u64,
    pub name: String,
    /// The card, and which of its sinks this is. PipeWire's stand-in for a
    /// computer without any output has none.
    pub card: Option<u64>,
    pub number: Option<u64>,
    /// The port in use, such as the speakers or the headphones. PipeWire
    /// remembers a volume and a mute for each. Empty when it is not known.
    pub port: String,
}

impl Sink {
    /// The name with the port, by which a mute is written down.
    pub fn label(&self) -> String {
        format!("{} {}", self.name, self.port).trim_end().into()
    }

    /// Whether `entry` is this one, also when its port was not known then.
    pub fn is(&self, entry: &str) -> bool {
        entry == self.label() || entry == self.name
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// The same after a restart, unlike PipeWire's ids.
    pub key: String,
    pub kind: i32,
    pub name: String,
    /// The card and its profile with this output. None for Bluetooth, where
    /// WirePlumber chooses the profile.
    pub profile: Option<(u64, u64)>,
    /// Whether that profile is in use.
    pub ready: bool,
    pub sink: Option<Sink>,
    /// Known to be plugged in, in use, and PipeWire's own order.
    pub rank: (bool, bool, u64),
}

impl Output {
    /// What its volume is remembered by. The speakers and the headphones of a
    /// card are one output, but what suits the one is too loud for the other.
    pub fn volume_key(&self) -> String {
        match &self.sink {
            Some(sink) if self.kind != TV && !sink.port.is_empty() => {
                format!("{}/{}", self.key, sink.port)
            }
            _ => self.key.clone(),
        }
    }
}

/// All that PC TV needs from one `pw-dump`.
#[derive(Debug, Default)]
pub struct Dump {
    pub outputs: Vec<Output>,
    pub sinks: Vec<Sink>,
    /// The name of the sink in use.
    pub default: Option<String>,
}

impl Dump {
    pub fn read(objects: &[Value]) -> Self {
        let sinks = objects.iter().filter(|o| class(o, "Audio/Sink"));
        let sinks: Vec<_> = sinks.filter_map(|o| sink(o, objects)).collect();
        let cards = objects.iter().filter(|o| class(o, "Audio/Device"));
        let mut outputs: Vec<_> = cards.flat_map(|card| of_card(card, &sinks)).collect();
        outputs.sort_by(|a, b| (a.kind, &a.key).cmp(&(b.kind, &b.key)));
        let default = objects
            .iter()
            .flat_map(|o| list(&o["metadata"]))
            .find(|entry| entry["key"] == "default.audio.sink")
            .and_then(|entry| Some(entry["value"]["name"].as_str()?.into()));
        Self {
            outputs,
            sinks,
            default,
        }
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn class(object: &Value, name: &str) -> bool {
    object["info"]["props"]["media.class"] == name
}

fn sink(object: &Value, objects: &[Value]) -> Option<Sink> {
    let props = &object["info"]["props"];
    let (card, number) = (&props["device.id"], &props["card.profile.device"]);
    let route = objects
        .iter()
        .filter(|o| class(o, "Audio/Device") && o["id"] == *card)
        .flat_map(|o| list(&o["info"]["params"]["Route"]))
        .find(|r| r["direction"] == "Output" && r["device"] == *number);
    Some(Sink {
        id: object["id"].as_u64()?,
        name: text(&props["node.name"]).into(),
        card: card.as_u64(),
        number: number.as_u64(),
        port: route.map_or("", |r| text(&r["name"])).into(),
    })
}

/// The numbers of a profile's sinks, from classes such as
/// `[1, ["Audio/Sink", 1, "card.profile.devices", [6]]]`.
fn numbers(profile: &Value) -> Vec<u64> {
    list(&profile["classes"])
        .iter()
        .filter(|class| class[0] == "Audio/Sink")
        .flat_map(|class| list(&class[3]))
        .filter_map(Value::as_u64)
        .collect()
}

/// The port in use on a sink, such as headphones before speakers. PipeWire
/// knows of some ports whether something is plugged in.
fn route(params: &Value, profile: u64, number: Option<u64>) -> Option<&Value> {
    let has = |values: &Value, n| list(values).iter().any(|v| v.as_u64() == Some(n));
    list(&params["EnumRoute"])
        .iter()
        .filter(|r| r["direction"] == "Output" && has(&r["profiles"], profile))
        .filter(|r| number.is_some_and(|n| has(&r["devices"], n)))
        .max_by_key(|r| {
            let state = text(&r["available"]);
            (state == "yes", state != "no", r["priority"].as_u64())
        })
}

/// A value of a port's `info`, a count followed by keys and values in turn.
fn info<'a>(route: &'a Value, key: &str) -> &'a str {
    let mut fields = list(&route["info"]).iter().skip_while(|v| **v != key);
    fields.nth(1).map_or("", text)
}

/// The outputs of a card that something is plugged into. HDMI counts only when
/// PipeWire knows that, other outputs unless it knows the opposite. Each HDMI
/// port is an output of its own, the speakers and the headphones of a card are
/// one, as PipeWire moves between them by itself.
fn of_card(card: &Value, sinks: &[Sink]) -> Vec<Output> {
    let mut found: Vec<Output> = Vec::new();
    let Some(id) = card["id"].as_u64() else {
        return found;
    };
    let (props, params) = (&card["info"]["props"], &card["info"]["params"]);
    let key = text(&props["device.name"]);
    let description = text(&props["device.description"]);
    let sink = |number: Option<u64>| {
        let mut own = sinks.iter().filter(|s| s.card == Some(id));
        own.find(|s| number.is_none() || s.number == number)
            .cloned()
    };
    if props["device.api"] == "bluez5" {
        // Without a sink it is off or has no speakers.
        found.extend(sink(None).map(|sink| Output {
            key: key.into(),
            kind: OTHER,
            name: description.into(),
            profile: None,
            ready: true,
            sink: Some(sink),
            rank: Default::default(),
        }));
        return found;
    }
    let now = params["Profile"][0]["index"].as_u64();
    for profile in list(&params["EnumProfile"]) {
        let title = text(&profile["name"]);
        let Some(index) = profile["index"].as_u64() else {
            continue;
        };
        if matches!(title, "off" | "pro-audio") || profile["available"] == "no" {
            continue;
        }
        let mut sinks: Vec<_> = numbers(profile).into_iter().map(Some).collect();
        if sinks.is_empty() && title.starts_with("output:") {
            sinks.push(None);
        }
        for number in sinks {
            let route = route(params, index, number);
            let port = route.map_or(title, |r| text(&r["name"]));
            let tv = port.to_lowercase().contains("hdmi")
                || route.is_some_and(|r| info(r, "port.type") == "hdmi");
            let state = text(route.map_or(&profile["available"], |r| &r["available"]));
            if state == "no" || (tv && state != "yes") {
                continue;
            }
            let ready = now == Some(index);
            let screen = route.map_or("", |r| match info(r, "device.product.name") {
                "" => text(&r["description"]),
                name => name,
            });
            let new = Output {
                key: if tv {
                    format!("{key}/{port}")
                } else {
                    key.into()
                },
                kind: match tv {
                    true => TV,
                    false if props["device.bus"] == "usb" => OTHER,
                    false => LAPTOP,
                },
                name: if tv { screen } else { description }.into(),
                profile: Some((id, index)),
                ready,
                sink: sink(number).filter(|_| ready),
                rank: (
                    state == "yes",
                    ready,
                    profile["priority"].as_u64().unwrap_or_default(),
                ),
            };
            match found.iter_mut().find(|o| o.key == new.key) {
                Some(old) if old.rank >= new.rank => {}
                Some(old) => *old = new,
                None => found.push(new),
            }
        }
    }
    found
}

/// A laptop with a TV in its second HDMI port, the sound still on its speakers,
/// and Bluetooth headphones. Shortened to what is read, and what is beside it.
#[cfg(test)]
pub const SAMPLE: &str = r#"[
{"id": 34, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"}, "metadata": [
  {"subject": 0, "key": "default.audio.source", "type": "Spa:String:JSON", "value": {"name": "alsa_input.pci-0000_00_1f.3.analog-stereo"}},
  {"subject": 0, "key": "default.audio.sink", "type": "Spa:String:JSON", "value": {"name": "alsa_output.pci-0000_00_1f.3.analog-stereo"}}]},
{"id": 47, "type": "PipeWire:Interface:Device", "info": {
  "props": {"device.api": "alsa", "device.bus": "pci", "device.description": "Built-in Audio", "device.name": "alsa_card.pci-0000_00_1f.3", "media.class": "Audio/Device"},
  "params": {
    "EnumProfile": [
      {"index": 0, "name": "off", "description": "Off", "priority": 0, "available": "yes", "classes": [0]},
      {"index": 1, "name": "output:analog-stereo+input:analog-stereo", "priority": 6565, "available": "unknown",
        "classes": [2, ["Audio/Source", 1, "card.profile.devices", [0]], ["Audio/Sink", 1, "card.profile.devices", [6]]]},
      {"index": 2, "name": "output:hdmi-stereo", "priority": 5900, "available": "no", "classes": [1, ["Audio/Sink", 1, "card.profile.devices", [7]]]},
      {"index": 3, "name": "output:hdmi-stereo-extra1", "priority": 5700, "available": "yes", "classes": [1, ["Audio/Sink", 1, "card.profile.devices", [8]]]},
      {"index": 4, "name": "output:hdmi-surround-extra1", "priority": 600, "available": "yes", "classes": [1, ["Audio/Sink", 1, "card.profile.devices", [9]]]},
      {"index": 5, "name": "input:analog-stereo", "priority": 65, "available": "unknown", "classes": [1, ["Audio/Source", 1, "card.profile.devices", [0]]]},
      {"index": 6, "name": "pro-audio", "priority": 1, "available": "yes", "classes": [1, ["Audio/Sink", 2, "card.profile.devices", [2, 3]]]}],
    "Profile": [{"index": 1, "name": "output:analog-stereo+input:analog-stereo", "save": false}],
    "Route": [
      {"index": 0, "direction": "Input", "device": 0, "name": "analog-input-internal-mic"},
      {"index": 1, "direction": "Output", "device": 6, "name": "analog-output-speaker"}],
    "EnumRoute": [
      {"index": 0, "direction": "Input", "name": "analog-input-internal-mic", "priority": 8900, "available": "unknown", "info": [1, "port.type", "mic"], "profiles": [1, 5], "devices": [0]},
      {"index": 1, "direction": "Output", "name": "analog-output-speaker", "priority": 10000, "available": "unknown", "info": [1, "port.type", "speaker"], "profiles": [1], "devices": [6]},
      {"index": 2, "direction": "Output", "name": "analog-output-headphones", "priority": 9900, "available": "no", "info": [1, "port.type", "headphones"], "profiles": [1], "devices": [6]},
      {"index": 3, "direction": "Output", "name": "hdmi-output-0", "description": "HDMI / DisplayPort", "priority": 5900, "available": "no", "info": [1, "port.type", "hdmi"], "profiles": [2], "devices": [7]},
      {"index": 4, "direction": "Output", "name": "hdmi-output-1", "description": "HDMI / DisplayPort 2", "priority": 5800, "available": "yes",
        "info": [2, "port.type", "hdmi", "device.product.name", "SAMSUNG"], "profiles": [3, 4], "devices": [8, 9]}]}}},
{"id": 51, "type": "PipeWire:Interface:Node", "info": {"props": {"device.id": 47, "card.profile.device": 6, "media.class": "Audio/Sink", "node.name": "alsa_output.pci-0000_00_1f.3.analog-stereo"}}},
{"id": 52, "type": "PipeWire:Interface:Node", "info": {"props": {"device.id": 47, "card.profile.device": 0, "media.class": "Audio/Source", "node.name": "alsa_input.pci-0000_00_1f.3.analog-stereo"}}},
{"id": 80, "type": "PipeWire:Interface:Device", "info": {
  "props": {"device.api": "bluez5", "device.bus": "bluetooth", "device.description": "WH-1000XM4", "device.name": "bluez_card.AA_BB_CC_DD_EE_FF", "media.class": "Audio/Device"},
  "params": {"Profile": [{"index": 131073, "name": "a2dp-sink", "save": true}]}}},
{"id": 85, "type": "PipeWire:Interface:Node", "info": {"props": {"device.id": 80, "media.class": "Audio/Sink", "node.name": "bluez_output.AA_BB_CC_DD_EE_FF.1"}}},
{"id": 90, "type": "PipeWire:Interface:Client", "info": null}
]"#;

#[test]
fn outputs_from_pw_dump() {
    let read = |text: &str| Dump::read(&serde_json::from_str::<Vec<Value>>(text).unwrap());
    let list = |dump: &Dump| -> Vec<_> {
        let row = |o: &Output| {
            (
                o.kind,
                o.name.clone(),
                o.profile,
                o.sink.as_ref().map(|s| s.id),
            )
        };
        dump.outputs.iter().map(row).collect()
    };
    let headphones = (OTHER, "WH-1000XM4".to_string(), None, Some(85));
    let speakers = |sink| (LAPTOP, "Built-in Audio".to_string(), Some((47, 1)), sink);
    let dump = read(SAMPLE);
    let tv = (TV, "SAMSUNG".to_string(), Some((47, 3)), None);
    let all = vec![tv, speakers(Some(51)), headphones.clone()];
    assert_eq!(list(&dump), all);
    let keys: Vec<_> = dump.outputs.iter().map(|o| o.key.as_str()).collect();
    let tv = "alsa_card.pci-0000_00_1f.3/hdmi-output-1";
    let keys_expected = [
        tv,
        "alsa_card.pci-0000_00_1f.3",
        "bluez_card.AA_BB_CC_DD_EE_FF",
    ];
    assert_eq!(keys, keys_expected);
    let default = dump.default.as_deref();
    assert_eq!(default, Some("alsa_output.pci-0000_00_1f.3.analog-stereo"));
    // The port in use counts for the volume and the mute. Bluetooth here has none.
    let speaker = "alsa_card.pci-0000_00_1f.3/analog-output-speaker";
    assert_eq!(dump.outputs[1].volume_key(), speaker);
    let labels: Vec<_> = dump.sinks.iter().map(Sink::label).collect();
    let labels_expected = [
        "alsa_output.pci-0000_00_1f.3.analog-stereo analog-output-speaker",
        "bluez_output.AA_BB_CC_DD_EE_FF.1",
    ];
    assert_eq!(labels, labels_expected);
    // The TV unplugged, and headphones off, which leaves the card without a sink.
    let away = SAMPLE
        .replace(r#"5800, "available": "yes""#, r#"5800, "available": "no""#)
        .replace(r#""device.id": 80"#, r#""device.id": 99"#);
    assert_eq!(list(&read(&away)), [speakers(Some(51))]);
    // On a USB card the same outputs go by its name.
    let usb = SAMPLE.replace(r#""device.bus": "pci""#, r#""device.bus": "usb""#);
    assert_eq!(read(&usb).outputs[1].kind, OTHER);
    // Without any output PipeWire has a stand-in that belongs to no card.
    let none = r#"[{"id": 35, "info": {"props": {"media.class": "Audio/Sink", "node.name": "auto_null"}}},
        {"id": 34, "metadata": [{"key": "default.audio.sink", "value": null}]}]"#;
    let none = read(none);
    assert!(none.outputs.is_empty() && none.default.is_none());
    assert_eq!(none.sinks[0].card, None);
}

/// Newer laptops have one profile with a sink for each port.
#[test]
fn outputs_that_share_a_profile() {
    let sample = r#"[
{"id": 47, "info": {
  "props": {"device.api": "alsa", "device.bus": "pci", "device.name": "alsa_card.pci-0000_00_1f.3-platform-sof", "media.class": "Audio/Device"},
  "params": {
    "EnumProfile": [
      {"index": 1, "name": "HiFi (HDMI1, HDMI2, Mic, Speaker)", "priority": 8000, "available": "yes",
        "classes": [2, ["Audio/Source", 1, "card.profile.devices", [4]], ["Audio/Sink", 3, "card.profile.devices", [1, 2, 3]]]}],
    "Profile": [{"index": 1}],
    "EnumRoute": [
      {"direction": "Output", "name": "[Out] HDMI1", "priority": 500, "available": "yes", "info": [1, "port.type", "hdmi"], "profiles": [1], "devices": [1]},
      {"direction": "Output", "name": "[Out] HDMI2", "priority": 600, "available": "no", "info": [1, "port.type", "hdmi"], "profiles": [1], "devices": [2]},
      {"direction": "Output", "name": "[Out] Speaker", "priority": 100, "available": "unknown", "info": [1, "port.type", "speaker"], "profiles": [1], "devices": [3]}]}}},
{"id": 61, "info": {"props": {"device.id": 47, "card.profile.device": 1, "media.class": "Audio/Sink", "node.name": "HDMI1__sink"}}},
{"id": 62, "info": {"props": {"device.id": 47, "card.profile.device": 2, "media.class": "Audio/Sink", "node.name": "HDMI2__sink"}}},
{"id": 63, "info": {"props": {"device.id": 47, "card.profile.device": 3, "media.class": "Audio/Sink", "node.name": "Speaker__sink"}}}]"#;
    let dump = Dump::read(&serde_json::from_str::<Vec<Value>>(sample).unwrap());
    let row = |o: &Output| (o.kind, o.ready, o.sink.as_ref().map(|s| s.id));
    let rows: Vec<_> = dump.outputs.iter().map(row).collect();
    assert_eq!(rows, [(TV, true, Some(61)), (LAPTOP, true, Some(63))]);
}
