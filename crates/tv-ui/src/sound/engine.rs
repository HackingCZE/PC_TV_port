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
