//! Short, quiet sounds that confirm a key in the menu. They are computed here,
//! so there are no recordings to ship, and played by PipeWire's own player.
use crate::{Page, Ui};
use slint::platform::Key;
use std::process::{Child, Command, Stdio};
use std::{cell::RefCell, io::Write};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sound {
    Move,
    /// The focus has nowhere to go.
    Edge,
    Ok,
    Back,
}

/// What a key can change in the menu.
#[derive(Clone, PartialEq)]
pub struct Place {
    page: Page,
    focus: i32,
    section: i32,
    volume: i32,
}

pub fn place(ui: &Ui) -> Place {
    Place {
        page: ui.get_page(),
        focus: ui.get_focus_id(),
        section: ui.get_section(),
        volume: ui.get_volume(),
    }
}

fn pick(key: char, changed: bool) -> Option<Sound> {
    let is = |keys: &[Key]| keys.iter().any(|k| key == char::from(*k));
    if is(&[
        Key::LeftArrow,
        Key::RightArrow,
        Key::UpArrow,
        Key::DownArrow,
    ]) {
        Some(if changed { Sound::Move } else { Sound::Edge })
    } else if is(&[Key::Return]) {
        Some(Sound::Ok)
    } else if is(&[Key::Escape, Key::Backspace, Key::Home]) && changed {
        Some(Sound::Back)
    } else {
        None
    }
}

/// One fading tone after another, each with its pitch and length in
/// milliseconds, as a WAV file.
fn wav(tones: &[(f32, f32)], loudness: f32) -> Vec<u8> {
    const RATE: u32 = 48_000;
    let mut samples = Vec::new();
    for &(pitch, length) in tones {
        let count = (RATE as f32 * length / 1000.) as u32;
        for n in 0..count {
            let time = n as f32 / RATE as f32;
            // A short rise, as a tone that starts at once crackles.
            let rise = (time / 0.002).min(1.);
            let fade = (1. - n as f32 / count as f32).powi(3);
            let wave = (time * pitch * std::f32::consts::TAU).sin();
            let level = wave * rise * fade * loudness * f32::from(i16::MAX);
            samples.extend((level as i16).to_le_bytes());
        }
    }
    let mut file = b"RIFF".to_vec();
    file.extend((36 + samples.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((samples.len() as u32).to_le_bytes());
    file.extend(samples);
    file
}

struct Player {
    files: [tempfile::NamedTempFile; 4],
    last: Option<Child>,
}

impl Player {
    fn new() -> std::io::Result<Self> {
        let file = |tones: &[(f32, f32)], loudness| -> std::io::Result<_> {
            let mut file = tempfile::NamedTempFile::new()?;
            file.write_all(&wav(tones, loudness))?;
            Ok(file)
        };
        Ok(Self {
            files: [
                file(&[(1250., 35.)], 0.12)?,
                file(&[(240., 50.)], 0.14)?,
                file(&[(1050., 35.), (1570., 60.)], 0.13)?,
                file(&[(1050., 35.), (700., 60.)], 0.12)?,
            ],
            last: None,
        })
    }

    /// A held arrow comes faster than the sound ends. Then it is left out, so
    /// nothing waits in a queue.
    fn play(&mut self, sound: Sound) {
        if let Some(last) = &mut self.last
            && matches!(last.try_wait(), Ok(None))
        {
            return;
        }
        self.last = Command::new("pw-play")
            .args(["--latency", "20ms"])
            .arg(self.files[sound as usize].path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
    }
}

thread_local! {
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
}

/// Plays the sound of `key`, which the menu has just handled at `before`.
pub fn key(ui: &Ui, before: Place, key: &str) {
    let silent = matches!(before.page, Page::Browser | Page::Video | Page::Photos);
    if silent || !ui.get_clicks() || ui.get_demo() || cfg!(test) {
        return;
    }
    let changed = place(ui) != before;
    let Some(sound) = key.chars().next().and_then(|key| pick(key, changed)) else {
        return;
    };
    PLAYER.with_borrow_mut(|player| {
        if player.is_none() {
            *player = Player::new().ok();
        }
        if let Some(player) = player {
            player.play(sound);
        }
    });
}

#[test]
fn keys_have_their_sounds() {
    let key = |key: Key, changed| pick(key.into(), changed);
    assert_eq!(key(Key::DownArrow, true), Some(Sound::Move));
    assert_eq!(key(Key::DownArrow, false), Some(Sound::Edge));
    assert_eq!(key(Key::Return, false), Some(Sound::Ok));
    assert_eq!(key(Key::Escape, true), Some(Sound::Back));
    // Backspace that deletes a letter, and typing.
    assert_eq!(key(Key::Backspace, false), None);
    assert_eq!(pick('a', true), None);
}

#[test]
fn a_sound_is_a_wav_file_that_fades_out() {
    let file = wav(&[(1000., 10.)], 0.5);
    assert_eq!(file.len(), 44 + 480 * 2);
    assert_eq!((&file[..4], &file[36..40]), (&b"RIFF"[..], &b"data"[..]));
    assert_eq!(file[40..44], 960u32.to_le_bytes());
    assert_eq!(file[44 + 958..], [0, 0]);
    let loudest = file[44..]
        .chunks(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .max();
    assert!((6000..16384).contains(&loudest.unwrap()));
}
