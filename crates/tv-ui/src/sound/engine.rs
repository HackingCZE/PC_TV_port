//! Decides what to change in PipeWire, from the outputs it has, the choice of
//! the user and where the picture is, and keeps the choice, the volumes and the
//! mutes of its own in `sound.json`.
use super::outputs::{Dump, Output, TV};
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
    /// In percent, by the key of the output.
    volumes: BTreeMap<String, i32>,
    /// The sinks that PC TV itself has muted, by name. PipeWire remembers a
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
    /// With the name of the sink.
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
    /// The output and the sink that play now.
    playing: Option<String>,
    sink: Option<String>,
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
        self.playing = dump.outputs.iter().find(plays).map(|o| o.key.clone());
        self.sink = dump.default.clone();
        let target = self.target(&dump.outputs);
        self.gone = matches!(target, Target::Gone);
        let Target::Output(output) = target else {
            self.aim = None;
            if !self.gone {
                self.unmute(dump, &mut orders);
            } else if !silent
                && !self.allowed
                && let Some(sink) = dump.sinks.iter().find(|s| Some(&*s.name) == default)
                && sink.card.is_some()
            {
                self.saved.muted.insert(sink.name.clone());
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
                self.tries = 0;
                self.seen |= self.tv == Some(true) && output.kind == TV;
                self.arrive(output, false, &mut orders);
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
        if let Some(percent) = self.saved.volumes.get(&output.key) {
            orders.push(Order::Volume(sink.id, *percent));
        } else if moved && output.kind == TV {
            self.saved.volumes.insert(output.key.clone(), 100);
            self.unsaved = true;
            orders.push(Order::Volume(sink.id, 100));
            orders.push(Order::Unmute(sink.id, sink.name.clone()));
        }
    }

    /// Undoes the mutes PC TV has set, and no others. One of a sink that is not
    /// there now waits until the sink is back.
    fn unmute(&self, dump: &Dump, orders: &mut Vec<Order>) {
        let ours = dump
            .sinks
            .iter()
            .filter(|s| self.saved.muted.contains(&s.name));
        orders.extend(ours.map(|s| Order::Unmute(s.id, s.name.clone())));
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
        if let Some(key) = &self.playing {
            self.saved.volumes.insert(key.clone(), percent);
            self.unsaved = true;
        }
    }

    /// The user has turned the sound off or on. On also counts while the
    /// chosen output is gone, until it is back.
    pub fn mute(&mut self, muted: bool) {
        if muted {
            return;
        }
        self.allowed = self.gone;
        let sink = self.sink.as_ref();
        if sink.is_some_and(|s| self.saved.muted.remove(s)) {
            self.save();
        }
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
        let silent = run("wpctl", &["get-volume", SINK]).and_then(|text| volume(&text));
        let orders = self.plan(&dump, silent.is_some_and(|(_, muted)| muted));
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
