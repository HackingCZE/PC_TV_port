//! Short, quiet sounds that confirm a key in the menu. They are computed here,
//! so there are no recordings to ship, and played by PipeWire's own player.
use crate::{Page, Section, Ui};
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
    section: Section,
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

/// The four sounds in the order of `Sound`, quiet (1), normal (2) or loud (3)
/// as in `Ui.clicks`. The loudness is in the samples and not an option of
/// pw-play, because PipeWire remembers a volume for each program.
fn sounds(level: i32) -> [Vec<u8>; 4] {
    let gain = match level {
        1 => 0.4,
        2 => 1.,
        _ => 2.5,
    };
    [
        wav(&[(1250., 35.)], 0.12 * gain),
        wav(&[(240., 50.)], 0.14 * gain),
        wav(&[(1050., 35.), (1570., 60.)], 0.13 * gain),
        wav(&[(1050., 35.), (700., 60.)], 0.12 * gain),
    ]
}

fn files(level: i32) -> std::io::Result<Vec<tempfile::NamedTempFile>> {
    let file = |sound: Vec<u8>| -> std::io::Result<_> {
        let mut file = tempfile::NamedTempFile::new()?;
        file.write_all(&sound)?;
        Ok(file)
    };
    sounds(level).into_iter().map(file).collect()
}

struct Player {
    /// The loudness the files are made for, 0 before the first sound.
    level: i32,
    files: Vec<tempfile::NamedTempFile>,
    last: Option<Child>,
}

impl Player {
    /// Makes the files for a new loudness, and again after Debian cleared them
    /// from /tmp, which it does with files not used for ten days.
    fn prepare(&mut self, level: i32) -> std::io::Result<()> {
        if self.level != level || self.files.iter().any(|f| !f.path().exists()) {
            self.files = files(level)?;
            self.level = level;
        }
        Ok(())
    }

    /// A held arrow or a turned wheel comes faster than the sound ends. Then it
    /// is left out, so nothing waits in a queue.
    fn play(&mut self, sound: Sound, level: i32) {
        if let Some(last) = &mut self.last
            && matches!(last.try_wait(), Ok(None))
        {
            return;
        }
        if self.prepare(level).is_err() {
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
    static PLAYER: RefCell<Player> = const {
        RefCell::new(Player { level: 0, files: Vec::new(), last: None })
    };
}

fn play(ui: &Ui, page: Page, sound: Sound) {
    let silent = matches!(page, Page::Browser | Page::Video | Page::Photos);
    let level = ui.get_clicks();
    if silent || level == 0 || ui.get_demo() || cfg!(test) {
        return;
    }
    PLAYER.with_borrow_mut(|player| player.play(sound, level));
}

/// Plays the sound of `key`, which the menu has just handled at `before`.
pub fn key(ui: &Ui, before: Place, key: &str) {
    let changed = place(ui) != before;
    if let Some(sound) = key.chars().next().and_then(|key| pick(key, changed)) {
        play(ui, before.page, sound);
    }
}

/// Plays the sound of the wheel over a list, which moved the focus or did not.
pub fn wheel(ui: &Ui, moved: bool) {
    let sound = if moved { Sound::Move } else { Sound::Edge };
    play(ui, ui.get_page(), sound);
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

#[test]
fn each_loudness_is_louder_and_none_is_cut_off() {
    let peaks = |level| {
        sounds(level).map(|file| {
            let samples = file[44..].chunks(2);
            let levels = samples.map(|b| i16::from_le_bytes([b[0], b[1]]));
            levels.max().unwrap()
        })
    };
    let [quiet, normal, loud] = [1, 2, 3].map(peaks);
    for sound in 0..4 {
        assert!(quiet[sound] * 2 < normal[sound]);
        assert!(normal[sound] * 2 < loud[sound]);
        assert!(loud[sound] < i16::MAX / 2);
    }
}

#[test]
fn files_cleared_from_tmp_are_made_again() {
    let mut player = Player {
        level: 0,
        files: Vec::new(),
        last: None,
    };
    player.prepare(2).unwrap();
    let path = player.files[0].path().to_owned();
    player.prepare(2).unwrap();
    assert_eq!(player.files[0].path(), path);
    std::fs::remove_file(path).unwrap();
    player.prepare(2).unwrap();
    assert!(player.files.iter().all(|f| f.path().exists()));
}
