//! Decides what to change in PipeWire, from the outputs it has, the choice of
//! the user and where the picture is, and keeps the choice, the volumes and the
//! mutes of its own in `sound.json`.
use super::outputs::{Dump, Output, Sink, TV};
use super::page::{PICTURE_ROW, View};
use super::{PICTURE, Step, beside_picture, step};
use crate::SoundOutput;
use crate::indicators::{SINK, run, volume};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::{fs, io, path::Path};

/// An output chosen in Settings.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub key: String,
    pub kind: i32,
    pub name: String,
}

/// `sound.json` in the configuration folder.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
struct Saved {
    /// None follows the picture.
    output: Option<Choice>,
    /// In percent, by `Output::volume_key`.
    volumes: BTreeMap<String, i32>,
    /// The sinks that PC TV itself has muted, by label. PipeWire remembers a
    /// mute, also of a sink that is gone, so this has to outlive a restart.
    muted: BTreeSet<String>,
}

impl Saved {
    fn load(dir: &Path) -> Self {
        let data = fs::read(dir.join("sound.json")).unwrap_or_default();
        serde_json::from_slice(&data).unwrap_or_default()
    }

    fn store(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&file, self)?;
        file.as_file().sync_all()?;
        file.persist(dir.join("sound.json"))?;
        Ok(())
    }
}

/// What to ask `wpctl` for.
#[derive(Debug, PartialEq)]
enum Order {
    Profile(u64, u64),
    Default(u64),
    Volume(u64, i32),
    Mute(u64),
    /// With its entry in `Saved::muted`.
    Unmute(u64, String),
}

impl Order {
    fn args(&self) -> Vec<String> {
        let (verb, id, value) = match self {
            Self::Profile(card, index) => ("set-profile", card, Some(index.to_string())),
            Self::Default(id) => ("set-default", id, None),
            Self::Volume(id, percent) => ("set-volume", id, Some(format!("{percent}%"))),
            Self::Mute(id) => ("set-mute", id, Some("1".into())),
            Self::Unmute(id, _) => ("set-mute", id, Some("0".into())),
        };
        let mut args = vec![verb.into(), id.to_string()];
        args.extend(value);
        args
    }
}

/// How often one output is tried. A card can refuse a profile for good.
const TRIES: u32 = 20;

enum Target<'a> {
    Output(&'a Output),
    /// The output chosen, or the TV's while the picture is there, went away.
    Gone,
    /// Nothing to prefer, so PipeWire's own choice stays.
    Any,
}

#[derive(Default)]
pub struct Sound {
    saved: Saved,
    unsaved: bool,
    /// Whether the picture is on the TV. None while PC TV does not set the screen.
    tv: Option<bool>,
    /// The TV has played the sound since the picture went there. A monitor
    /// without speakers never does, and then the laptop's stay on.
    seen: bool,
    /// The output aimed at, whether its volume is set, and the tries so far.
    aim: Option<String>,
    arrived: bool,
    tries: u32,
    gone: bool,
    /// The user has turned the sound on although the output is gone.
    allowed: bool,
    /// The output that plays now, what its volume is remembered by and its sink.
    playing: Option<String>,
    level: Option<String>,
    sink: Option<Sink>,
    busy: bool,
}

impl Sound {
    fn target<'a>(&self, outputs: &'a [Output]) -> Target<'a> {
        let found = match (&self.saved.output, self.tv) {
            (Some(choice), _) => outputs
                .iter()
                .find(|o| o.key == choice.key)
                // The cable may be in another HDMI port now.
                .or_else(|| beside_picture(outputs, true).filter(|_| choice.kind == TV)),
            (None, Some(tv)) => beside_picture(outputs, tv),
            (None, None) => return Target::Any,
        };
        match found {
            Some(output) => Target::Output(output),
            None if self.saved.output.is_some() || self.seen => Target::Gone,
            None => Target::Any,
        }
    }

    /// What to change now, from what PipeWire has. `silent` is whether the sink
    /// in use is muted.
    fn plan(&mut self, dump: &Dump, silent: bool) -> Vec<Order> {
        let mut orders = Vec::new();
        let default = dump.default.as_deref();
        let plays = |o: &&Output| o.sink.as_ref().is_some_and(|s| Some(&*s.name) == default);
        let playing = dump.outputs.iter().find(plays);
        self.playing = playing.map(|o| o.key.clone());
        self.level = playing.map(Output::volume_key);
        let current = dump.sinks.iter().find(|s| Some(&*s.name) == default);
        self.sink = current.cloned();
        let target = self.target(&dump.outputs);
        self.gone = matches!(target, Target::Gone);
        let Target::Output(output) = target else {
            self.aim = None;
            if !self.gone {
                self.unmute(dump, &mut orders);
            } else if !silent
                && !self.allowed
                && let Some(sink) = current
                && sink.card.is_some()
            {
                self.saved.muted.insert(sink.label());
                orders.push(Order::Mute(sink.id));
            }
            return orders;
        };
        self.allowed = false;
        if self.aim.as_ref() != Some(&output.key) {
            self.aim = Some(output.key.clone());
            (self.arrived, self.tries) = (false, 0);
        }
        match step(output, default) {
            Some(Step::Done) => {
                // PipeWire makes the only sink of a profile the default by itself.
                let moved = self.tries > 0;
                self.tries = 0;
                self.seen |= self.tv == Some(true) && output.kind == TV;
                self.arrive(output, moved, &mut orders);
                self.unmute(dump, &mut orders);
            }
            Some(_) if self.tries >= TRIES => {}
            Some(step) => {
                self.tries += 1;
                match step {
                    Step::Profile { card, index } => orders.push(Order::Profile(card, index)),
                    Step::Sink(id) => {
                        self.arrive(output, true, &mut orders);
                        orders.push(Order::Default(id));
                    }
                    Step::Done => {}
                }
            }
            None => {}
        }
        orders
    }

    /// Sets the volume remembered for the output, once. The first time on a TV
    /// it is full, as the TV has its own and PipeWire starts at 40 %.
    fn arrive(&mut self, output: &Output, moved: bool, orders: &mut Vec<Order>) {
        let Some(sink) = output.sink.as_ref().filter(|_| !self.arrived) else {
            return;
        };
        self.arrived = true;
        if let Some(percent) = self.saved.volumes.get(&output.volume_key()) {
            orders.push(Order::Volume(sink.id, *percent));
        } else if moved && output.kind == TV {
            self.saved.volumes.insert(output.volume_key(), 100);
            self.unsaved = true;
            orders.push(Order::Volume(sink.id, 100));
            orders.push(Order::Unmute(sink.id, sink.label()));
        }
    }

    /// A TV that played before PC TV moved the sound to it keeps its volume.
    /// Otherwise it would be new, and suddenly loud, the next time.
    fn keep(&mut self, dump: &Dump, percent: i32) {
        let playing = |o: &&Output| o.kind == TV && Some(&o.key) == self.playing.as_ref();
        if let Some(tv) = dump.outputs.iter().find(playing)
            && !self.saved.volumes.contains_key(&tv.volume_key())
        {
            self.saved.volumes.insert(tv.volume_key(), percent);
            self.unsaved = true;
        }
    }

    /// Undoes the mutes PC TV has set, and no others. One of a sink or a port
    /// that is not there now waits until it is back.
    fn unmute(&self, dump: &Dump, orders: &mut Vec<Order>) {
        for entry in &self.saved.muted {
            let sink = dump.sinks.iter().find(|s| s.is(entry));
            orders.extend(sink.map(|s| Order::Unmute(s.id, entry.clone())));
        }
    }

    pub fn load() -> Self {
        let dir = crate::config_dir();
        Self {
            saved: dir.map(|dir| Saved::load(&dir)).unwrap_or_default(),
            ..Self::default()
        }
    }

    pub fn save(&mut self) -> bool {
        self.unsaved = false;
        crate::config_dir().is_some_and(|dir| self.saved.store(&dir).is_ok())
    }

    /// In a quiet moment, as a held key changes the volume many times.
    pub fn save_volumes(&mut self) {
        if self.unsaved {
            self.save();
        }
    }

    /// The user has set the volume.
    pub fn volume(&mut self, percent: i32) {
        if let Some(key) = &self.level {
            self.saved.volumes.insert(key.clone(), percent);
            self.unsaved = true;
        }
    }

    /// The user has turned the sound off or on. On also counts while the
    /// chosen output is gone, until it is back. Off stays until the user ends it.
    pub fn mute(&mut self, muted: bool) {
        if self.own(muted) {
            self.save();
        }
    }

    /// Leaves the mute of the sink in use to the user. Whether it was PC TV's.
    fn own(&mut self, muted: bool) -> bool {
        self.allowed = self.gone && !muted;
        let before = self.saved.muted.len();
        if let Some(sink) = &self.sink {
            self.saved.muted.retain(|entry| !sink.is(entry));
        }
        self.saved.muted.len() < before
    }

    /// Uses an output from now on, or follows the picture again.
    pub fn choose(&mut self, choice: Option<Choice>) -> bool {
        self.saved.output = choice;
        (self.aim, self.allowed) = (None, false);
        self.save()
    }

    /// Whether the last look changed something, so that another one is due.
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Asks PipeWire, changes what has to change and gives what to show. None
    /// while PipeWire does not run.
    pub fn look(&mut self) -> Option<View> {
        let objects: Vec<Value> = serde_json::from_str(&run("pw-dump", &[])?).ok()?;
        let dump = Dump::read(&objects);
        let tv = [None, Some(false), Some(true)][PICTURE.load(Ordering::Relaxed) as usize];
        if self.tv != tv {
            (self.tv, self.seen) = (tv, false);
        }
        let now = run("wpctl", &["get-volume", SINK]).and_then(|text| volume(&text));
        let orders = self.plan(&dump, now.is_some_and(|(_, muted)| muted));
        if let Some((percent, _)) = now {
            self.keep(&dump, percent);
        }
        self.busy = !orders.is_empty();
        // Written down first, so that a crash right after leaves no mute behind.
        if orders.iter().any(|o| matches!(o, Order::Mute(_))) {
            self.save();
        }
        for order in orders {
            let args = order.args();
            let args: Vec<_> = args.iter().map(String::as_str).collect();
            if run("wpctl", &args).is_none() {
                eprintln!("PC TV could not change the sound output: wpctl {args:?}");
            } else if let Order::Unmute(_, name) = order
                && self.saved.muted.remove(&name)
            {
                self.save();
            }
        }
        Some(self.view(&dump))
    }

    fn view(&self, dump: &Dump) -> View {
        let row = |key: &str, kind, name: &str, gone| SoundOutput {
            key: key.into(),
            kind,
            name: name.into(),
            gone,
        };
        let auto = self.saved.output.is_none();
        let mut rows = vec![row("", PICTURE_ROW, "", auto && self.gone)];
        rows.extend(
            dump.outputs
                .iter()
                .map(|o| row(&o.key, o.kind, &o.name, false)),
        );
        if let Some(choice) = self.saved.output.as_ref().filter(|_| self.gone) {
            rows.push(row(&choice.key, choice.kind, &choice.name, true));
        }
        let place = |key: &Option<String>| {
            let key = key.as_deref()?;
            Some(rows.iter().position(|r| r.key == key)? as i32)
        };
        let chosen = match auto {
            true => 0,
            false if self.gone => rows.len() as i32 - 1,
            false => place(&self.aim).unwrap_or_default(),
        };
        let playing = match self.gone && !self.allowed {
            true => chosen,
            false => place(&self.playing).unwrap_or_default(),
        };
        View {
            rows,
            chosen,
            playing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::outputs::{LAPTOP, OTHER, SAMPLE};

    /// The parts of a laptop as `Dump` has them: one card with the speakers
    /// (sink 60) and HDMI (sink 61), of which only the profile in use has its
    /// sink, and headphones over Bluetooth (sink 80).
    fn laptop(tv: bool, on_tv: bool, headphones: bool, default: &str) -> Dump {
        let sink = |id, name: &str, card| Sink {
            id,
            name: name.into(),
            card: Some(card),
            number: None,
            port: String::new(),
        };
        let now = match on_tv {
            true => sink(61, "hdmi", 50),
            false => sink(60, "speakers", 50),
        };
        let output = |key: &str, kind, index, ready| Output {
            key: key.into(),
            kind,
            name: key.into(),
            profile: Some((50, index)),
            ready,
            sink: Some(now.clone()).filter(|_| ready),
            rank: (kind == TV, ready, 0),
        };
        let blue = sink(80, "blue", 70);
        let mut outputs = vec![output("laptop", LAPTOP, 1, !on_tv)];
        outputs.extend(tv.then(|| output("tv", TV, 3, on_tv)));
        outputs.extend(headphones.then(|| Output {
            profile: None,
            sink: Some(blue.clone()),
            ..output("blue", OTHER, 0, true)
        }));
        Dump {
            outputs,
            sinks: [vec![now], if headphones { vec![blue] } else { vec![] }].concat(),
            default: Some(default.into()),
        }
    }

    fn read(sample: &str) -> Dump {
        Dump::read(&serde_json::from_str::<Vec<Value>>(sample).unwrap())
    }

    /// `SAMPLE` with the card on the TV. The speakers have no sink then, and
    /// PipeWire has made the TV's the default by itself.
    fn sample_on_tv() -> String {
        SAMPLE
            .replace(r#""Profile": [{"index": 1"#, r#""Profile": [{"index": 3"#)
            .replace(r#""card.profile.device": 6"#, r#""card.profile.device": 8"#)
            .replace("alsa_output.pci-0000_00_1f.3.analog-stereo", "tv")
    }

    fn chosen(key: &str, kind: i32) -> Sound {
        let mut sound = Sound::default();
        sound.saved.output = Some(Choice {
            key: key.into(),
            kind,
            name: key.into(),
        });
        sound
    }

    /// As `look` does after `wpctl` has unmuted a sink.
    fn unmuted(sound: &mut Sound, orders: &[Order]) {
        for order in orders {
            if let Order::Unmute(_, name) = order {
                sound.saved.muted.remove(name);
            }
        }
    }

    #[test]
    fn the_first_tv_gets_the_sound_at_full_volume_and_then_keeps_its_own() {
        let mut sound = Sound {
            tv: Some(true),
            ..Sound::default()
        };
        let plan = sound.plan(&laptop(true, false, true, "speakers"), false);
        assert_eq!(plan, [Order::Profile(50, 3)]);
        let plan = sound.plan(&laptop(true, true, true, "blue"), false);
        let on = Order::Unmute(61, "hdmi".into());
        assert_eq!(plan, [Order::Volume(61, 100), on, Order::Default(61)]);
        assert_eq!(sound.plan(&laptop(true, true, true, "hdmi"), false), []);
        sound.volume(35);
        // The picture on the laptop and back on the TV.
        sound.tv = Some(false);
        let plan = sound.plan(&laptop(false, true, false, "hdmi"), false);
        assert_eq!(plan, [Order::Profile(50, 1)]);
        assert_eq!(
            sound.plan(&laptop(false, false, false, "speakers"), false),
            []
        );
        sound.tv = Some(true);
        let plan = sound.plan(&laptop(true, true, false, "hdmi"), false);
        assert_eq!(plan, [Order::Volume(61, 35)]);
    }

    #[test]
    fn a_first_tv_that_pipewire_switches_to_by_itself_gets_full_volume() {
        let (speakers, on_tv) = (read(SAMPLE), read(&sample_on_tv()));
        let mut sound = Sound {
            tv: Some(true),
            ..Sound::default()
        };
        assert_eq!(sound.plan(&speakers, false), [Order::Profile(47, 3)]);
        // As `look` does, with the 40 % that PipeWire starts at.
        let plan = sound.plan(&on_tv, false);
        sound.keep(&on_tv, 40);
        let full = [Order::Volume(51, 100), Order::Unmute(51, "tv".into())];
        assert_eq!(plan, full);
        assert_eq!(sound.saved.volumes.values().collect::<Vec<_>>(), [&100]);
        // What the user sets then stays, also after the picture was elsewhere.
        sound.volume(35);
        assert_eq!(sound.plan(&on_tv, false), []);
        sound.tv = Some(false);
        assert_eq!(sound.plan(&on_tv, false), [Order::Profile(47, 1)]);
        assert_eq!(sound.plan(&speakers, false), []);
        sound.tv = Some(true);
        assert_eq!(sound.plan(&speakers, false), [Order::Profile(47, 3)]);
        assert_eq!(sound.plan(&on_tv, false), [Order::Volume(51, 35)]);
    }

    #[test]
    fn without_the_tv_the_speakers_come_before_a_usb_headset() {
        let headset = r#"[
{"id": 95, "info": {
  "props": {"device.api": "alsa", "device.bus": "usb", "device.description": "USB Headset", "device.name": "alsa_card.usb-headset", "media.class": "Audio/Device"},
  "params": {
    "EnumProfile": [{"index": 1, "name": "output:analog-stereo+input:mono-fallback", "priority": 6501, "available": "yes", "classes": [1, ["Audio/Sink", 1, "card.profile.devices", [2]]]}],
    "Profile": [{"index": 1}],
    "EnumRoute": [{"direction": "Output", "name": "analog-output", "priority": 9900, "available": "unknown", "info": [1, "port.type", "analog"], "profiles": [1], "devices": [2]}]}}},
{"id": 96, "info": {"props": {"device.id": 95, "card.profile.device": 2, "media.class": "Audio/Sink", "node.name": "headset"}}},"#;
        let plug = |sample: &str| sample.replacen('[', headset, 1);
        let unplug = |sample: &str| {
            let port = r#""priority": 5800, "available": "#;
            sample.replace(&format!(r#"{port}"yes""#), &format!(r#"{port}"no""#))
        };
        let mut sound = Sound {
            tv: Some(true),
            ..Sound::default()
        };
        let on_tv = plug(&sample_on_tv());
        assert_eq!(sound.plan(&read(&on_tv), false), []);
        // The card is still on the TV's profile, so only the headset has a sink.
        sound.tv = Some(false);
        let gone = unplug(&on_tv);
        assert_eq!(sound.plan(&read(&gone), false), [Order::Profile(47, 1)]);
        let speakers = plug(SAMPLE);
        assert_eq!(sound.plan(&read(&unplug(&speakers)), false), []);
        // Without speakers, and nothing in the jack, the headset is used.
        let port = r#""priority": 10000, "available": "#;
        let none = gone.replace(&format!(r#"{port}"unknown""#), &format!(r#"{port}"no""#));
        assert_eq!(sound.plan(&read(&none), false), [Order::Default(96)]);
        // The TV is back.
        sound.tv = Some(true);
        let plan = sound.plan(&read(&speakers), false);
        assert_eq!(plan, [Order::Profile(47, 3)]);
    }

    #[test]
    fn a_tv_that_played_already_does_not_get_loud_later() {
        let mut sound = chosen("tv", TV);
        let on_tv = laptop(true, true, true, "hdmi");
        assert_eq!(sound.plan(&on_tv, false), []);
        sound.keep(&on_tv, 40);
        // Unplugged and back, with the sound on the headphones meanwhile.
        let away = laptop(false, false, true, "blue");
        assert_eq!(sound.plan(&away, false), [Order::Mute(80)]);
        sound.keep(&away, 70);
        let plan = sound.plan(&laptop(true, true, true, "blue"), false);
        assert_eq!(plan, [Order::Volume(61, 40), Order::Default(61)]);
        assert_eq!(sound.saved.volumes.len(), 1);
    }

    #[test]
    fn a_chosen_output_that_is_gone_is_silent_until_it_is_back() {
        let mut sound = chosen("tv", TV);
        assert_eq!(sound.plan(&laptop(true, true, false, "hdmi"), false), []);
        // Unplugged, PipeWire goes on with the speakers. Those are muted once.
        let speakers = laptop(false, false, false, "speakers");
        assert_eq!(sound.plan(&speakers, false), [Order::Mute(60)]);
        assert_eq!(sound.plan(&speakers, true), []);
        let view = sound.view(&speakers);
        assert_eq!((view.chosen, view.playing), (2, 2));
        assert!(view.rows[2].gone && !view.rows[0].gone);
        // Back on the TV the mute of the speakers waits, as they have no sink.
        assert_eq!(sound.plan(&laptop(true, true, false, "hdmi"), false), []);
        assert!(sound.saved.muted.contains("speakers"));
        // Then the user chooses the speakers.
        sound.saved.output = chosen("laptop", LAPTOP).saved.output;
        let plan = sound.plan(&speakers, true);
        assert_eq!(plan, [Order::Unmute(60, "speakers".into())]);
        unmuted(&mut sound, &plan);
        assert_eq!(sound.plan(&speakers, false), []);
    }

    #[test]
    fn only_the_own_mute_is_undone() {
        // The user had the speakers muted before the headphones went away.
        let mut sound = chosen("blue", OTHER);
        let away = laptop(false, false, false, "speakers");
        assert_eq!(sound.plan(&away, true), []);
        let back = laptop(false, false, true, "blue");
        assert_eq!(sound.plan(&back, false), []);
        // A mute of its own on a sink that is still there ends at once.
        assert_eq!(sound.plan(&away, false), [Order::Mute(60)]);
        let plan = sound.plan(&back, false);
        assert_eq!(plan, [Order::Unmute(60, "speakers".into())]);
        // The user turns the sound off just as PC TV does. That stays.
        unmuted(&mut sound, &plan);
        assert_eq!(sound.plan(&away, false), [Order::Mute(60)]);
        assert!(sound.own(true));
        assert_eq!(sound.plan(&back, false), []);
    }

    #[test]
    fn speakers_and_headphones_have_a_volume_and_a_mute_each() {
        let at = |port: &str| {
            let mut dump = laptop(false, false, false, "speakers");
            dump.sinks[0].port = port.into();
            dump.outputs[0].sink = Some(dump.sinks[0].clone());
            dump
        };
        let mut sound = chosen("tv", TV);
        assert_eq!(sound.plan(&at("speaker"), false), [Order::Mute(60)]);
        // The laptop chosen with headphones in it: the speakers still wait.
        sound.saved.output = chosen("laptop", LAPTOP).saved.output;
        assert_eq!(sound.plan(&at("headphones"), false), []);
        let plan = sound.plan(&at("speaker"), true);
        assert_eq!(plan, [Order::Unmute(60, "speakers speaker".into())]);
        unmuted(&mut sound, &plan);
        sound.volume(90);
        // The loud speakers do not make the headphones loud after a restart.
        let restarted = |port: &str| {
            let mut again = chosen("laptop", LAPTOP);
            again.saved.volumes = sound.saved.volumes.clone();
            again.plan(&at(port), false)
        };
        assert_eq!(restarted("headphones"), []);
        assert_eq!(restarted("speaker"), [Order::Volume(60, 90)]);
        // A mute from before the port was known ends too.
        sound.saved.muted.insert("speakers".into());
        let plan = sound.plan(&at("speaker"), true);
        assert_eq!(plan, [Order::Unmute(60, "speakers".into())]);
    }

    #[test]
    fn a_mute_outlives_a_restart_and_still_ends() {
        let mut sound = chosen("tv", TV);
        sound.plan(&laptop(false, false, false, "speakers"), false);
        let dir = tempfile::tempdir().unwrap();
        sound.saved.store(dir.path()).unwrap();
        let mut sound = Sound {
            saved: Saved::load(dir.path()),
            ..Sound::default()
        };
        assert_eq!(sound.saved.output, chosen("tv", TV).saved.output);
        let away = laptop(false, false, false, "speakers");
        assert_eq!(sound.plan(&away, true), []);
        // Follow the picture again, which is on the laptop.
        (sound.saved.output, sound.tv) = (None, Some(false));
        let plan = sound.plan(&away, true);
        assert_eq!(plan, [Order::Unmute(60, "speakers".into())]);
        // A missing or broken file chooses nothing.
        fs::write(dir.path().join("sound.json"), "{").unwrap();
        assert_eq!(Saved::load(dir.path()), Saved::default());
    }

    #[test]
    fn the_user_can_turn_the_sound_on_while_the_output_is_gone() {
        let mut sound = chosen("tv", TV);
        let away = laptop(false, false, false, "speakers");
        assert_eq!(sound.plan(&away, false), [Order::Mute(60)]);
        // What `mute` does, without writing the file.
        assert!(sound.own(false));
        assert_eq!(sound.plan(&away, false), []);
        assert_eq!(sound.view(&away).playing, 1);
        // The next time it is muted again.
        sound.plan(&laptop(true, true, false, "hdmi"), false);
        assert_eq!(sound.plan(&away, false), [Order::Mute(60)]);
    }

    #[test]
    fn following_the_picture_mutes_only_after_a_tv_with_sound() {
        // A monitor without speakers leaves the sound where it is.
        let mut sound = Sound {
            tv: Some(true),
            ..Sound::default()
        };
        let speakers = laptop(false, false, false, "speakers");
        assert_eq!(sound.plan(&speakers, false), []);
        // A TV whose sound goes away while the picture stays there.
        sound.plan(&laptop(true, true, false, "hdmi"), false);
        assert_eq!(sound.plan(&speakers, false), [Order::Mute(60)]);
        assert!(sound.view(&speakers).rows[0].gone);
        // The stand-in for no output at all is left alone.
        let mut none = Dump::default();
        none.default = Some("auto_null".into());
        assert_eq!(sound.plan(&none, false), []);
    }

    #[test]
    fn a_card_that_refuses_is_not_asked_for_ever() {
        let mut sound = chosen("tv", TV);
        let refused = laptop(true, false, false, "speakers");
        let asked = (0..100).filter(|_| !sound.plan(&refused, false).is_empty());
        assert_eq!(asked.count(), TRIES as usize);
        // A TV in another port than the one chosen is still the TV.
        let mut moved = chosen("tv in the first port", TV);
        let plan = moved.plan(&refused, false);
        assert_eq!(plan, [Order::Profile(50, 3)]);
    }

    #[test]
    fn orders_for_wpctl() {
        let args = |order: Order| order.args().join(" ");
        assert_eq!(args(Order::Profile(50, 3)), "set-profile 50 3");
        assert_eq!(args(Order::Default(61)), "set-default 61");
        assert_eq!(args(Order::Volume(61, 35)), "set-volume 61 35%");
        assert_eq!(args(Order::Mute(60)), "set-mute 60 1");
        assert_eq!(args(Order::Unmute(60, "speakers".into())), "set-mute 60 0");
    }
}
