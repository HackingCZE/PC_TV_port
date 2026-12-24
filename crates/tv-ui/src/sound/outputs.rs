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
        let sinks: Vec<_> = sinks.filter_map(sink).collect();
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

fn sink(object: &Value) -> Option<Sink> {
    let props = &object["info"]["props"];
    Some(Sink {
        id: object["id"].as_u64()?,
        name: text(&props["node.name"]).into(),
        card: props["device.id"].as_u64(),
        number: props["card.profile.device"].as_u64(),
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
