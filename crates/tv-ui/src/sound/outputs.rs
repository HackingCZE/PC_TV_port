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
