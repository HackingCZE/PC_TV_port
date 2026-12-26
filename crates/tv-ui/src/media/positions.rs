//! Where the videos were left, so that they can go on from there.
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

const FILE: &str = "positions.json";
/// The oldest are forgotten beyond this.
const KEPT: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Position {
    path: String,
    /// Another file of the same name starts from its beginning.
    size: u64,
    seconds: f64,
}

/// The first half a minute and the end credits are not worth coming back to.
fn worth(seconds: f64, length: f64) -> bool {
    seconds >= 30. && seconds < length * 0.95
}

/// Puts the video last with its new position, or forgets it.
fn update(list: &mut Vec<Position>, path: &str, size: u64, seconds: f64, length: f64) {
    list.retain(|position| position.path != path);
    if worth(seconds, length) {
        list.push(Position {
            path: path.to_owned(),
            size,
            seconds,
        });
    }
    list.drain(..list.len().saturating_sub(KEPT));
}

fn load(dir: &Path) -> Vec<Position> {
    let data = fs::read(dir.join(FILE)).unwrap_or_default();
    serde_json::from_slice(&data).unwrap_or_default()
}

pub fn find(dir: &Path, path: &Path, size: u64) -> Option<f64> {
    let path = path.to_str()?;
    let mut list = load(dir).into_iter();
    let position = list.find(|position| position.path == path && position.size == size)?;
    Some(position.seconds)
}

pub fn remember(dir: &Path, path: &Path, size: u64, seconds: f64, length: f64) -> io::Result<()> {
    let Some(path) = path.to_str() else {
        return Ok(());
    };
    let before = load(dir);
    let mut list = before.clone();
    update(&mut list, path, size, seconds, length);
    if list == before {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&file, &list)?;
    // As in preferences.rs, a power cut must not leave an empty file.
    file.as_file().sync_all()?;
    file.persist(dir.join(FILE))?;
    Ok(())
}

#[test]
fn a_video_goes_on_until_it_was_seen() {
    let dir = tempfile::tempdir().unwrap();
    let dir = &dir.path().join("config");
    let film = Path::new("/media/tv/STICK/film.mkv");
    assert_eq!(find(dir, film, 10), None);
    remember(dir, film, 10, 600.5, 5400.).unwrap();
    remember(dir, Path::new("/other.mkv"), 10, 60., 5400.).unwrap();
    assert_eq!(find(dir, film, 10), Some(600.5));
    assert_eq!(find(dir, film, 11), None, "another file");
    remember(dir, film, 10, 900., 5400.).unwrap();
    assert_eq!(find(dir, film, 10), Some(900.));
    // Seen to the end, or started again and left at once.
    for seconds in [5300., 10.] {
        remember(dir, film, 10, 900., 5400.).unwrap();
        remember(dir, film, 10, seconds, 5400.).unwrap();
        assert_eq!(find(dir, film, 10), None);
    }
    assert_eq!(find(dir, Path::new("/other.mkv"), 10), Some(60.));
    // A damaged file only forgets.
    fs::write(dir.join(FILE), "[{").unwrap();
    assert_eq!(find(dir, film, 10), None);
    remember(dir, film, 10, 900., 5400.).unwrap();
    assert_eq!(find(dir, film, 10), Some(900.));
}

#[test]
fn the_oldest_positions_are_forgotten() {
    let mut list = Vec::new();
    for number in 0..KEPT + 5 {
        update(&mut list, &number.to_string(), 1, 60., 600.);
    }
    assert_eq!(list.len(), KEPT);
    assert_eq!(list[0].path, "5");
    update(&mut list, "5", 1, 90., 600.);
    assert_eq!(list.last().unwrap().seconds, 90.);
    assert_eq!(list.len(), KEPT);
}
