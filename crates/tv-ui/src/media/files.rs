use super::usb::{self, Partition};
use crate::i18n::t;
use image::{ImageDecoder, ImageReader};
use slint::{Rgb8Pixel, SharedPixelBuffer};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Directory,
    Photo,
    Video,
    Other,
}

pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub detail: String,
    pub kind: Kind,
    pub size: u64,
}

/// The rows of the column beside the files.
const PLACES: usize = 8;

type Places = Vec<(String, PathBuf)>;

/// The places to choose from, and which of them are the first partition and the
/// first USB one. `own` are the partitions of the computer's own disks, with
/// their size on a second line, and `drives` the USB drives that PC TV mounted.
pub fn places(own: Vec<Partition>, drives: Places) -> (Places, usize, usize) {
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let windows = Path::new("/mnt/c/Users").join(env::var_os("USER").unwrap_or_default());
    let root = env::var_os("PC_TV_MEDIA_ROOT")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir());
    let base = root.as_ref().unwrap_or(&home);
    let mut places = Vec::new();
    for (id, name, folder) in [
        ("videos", "Videa", "Videos"),
        ("photos", "Fotky", "Pictures"),
        ("downloads", "Stažené", "Downloads"),
        ("documents", "Dokumenty", "Documents"),
    ] {
        let path = [base.join(folder), base.join(name), windows.join(folder)]
            .into_iter()
            .take(if root.is_some() { 2 } else { 3 })
            .find(|p| p.is_dir())
            .unwrap_or_else(|| base.clone());
        places.push((t(id).into(), path));
    }
    places.push((t("folder.home").into(), base.clone()));
    if windows.is_dir() {
        places.push(("Windows".into(), windows));
    }
    let room = PLACES - places.len();
    let add = |places: &mut Vec<_>, name: &str, path: &str| {
        if Path::new(path).is_dir() {
            places.push((name.into(), PathBuf::from(path)))
        }
    };
    // One row stays for USB. Without room for all partitions one row has them
    // all, see `read`.
    let together = own.len() >= room;
    let room = room - if together { 1 } else { own.len() };
    // The drives go first when there is not room for all.
    if drives.len() < room && !together {
        add(&mut places, t("disks"), "/mnt");
    }
    let first = places.len();
    if together {
        places.push((t("disks").into(), usb::PARTITIONS.into()));
    } else {
        places.extend(own.into_iter().map(|part| {
            let name = format!("{}\n{}", part.name, part.size);
            (name, part.start)
        }));
    }
    let usb = places.len();
    if drives.is_empty() || drives.len() > room {
        add(&mut places, "USB", "/media");
    } else {
        places.extend(drives);
    }
    (places, if together { usb } else { first }, usb)
}

pub fn read(path: &Path) -> io::Result<Vec<Entry>> {
    if path == Path::new(usb::PARTITIONS) {
        // Also those that are not open yet and have no folder there.
        let own = usb::own().into_iter().map(|part| Entry {
            path: part.start,
            name: part.name,
            detail: part.size,
            kind: Kind::Directory,
            size: 0,
        });
        return Ok(own.collect());
    }
    let mut entries = Vec::new();
    for item in fs::read_dir(path)?.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = item.path();
        let Ok(meta) = path.metadata() else { continue };
        if !meta.is_file() && !meta.is_dir() {
            continue;
        }
        let extension = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let kind = if meta.is_dir() {
            Kind::Directory
        } else {
            match extension.as_str() {
                "jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif" => Kind::Photo,
                "mp4" | "m4v" | "mkv" | "avi" | "mov" | "webm" | "mpeg" | "mpg" | "ts" | "m2ts"
                | "ogv" | "wmv" => Kind::Video,
                _ => Kind::Other,
            }
        };
        let detail = if kind == Kind::Directory {
            t("folder").into()
        } else if meta.len() < 1_048_576 {
            format!("{} kB", meta.len().div_ceil(1024))
        } else {
            format!("{:.1} MB", meta.len() as f64 / 1_048_576.).replace('.', t("decimal"))
        };
        entries.push(Entry {
            path,
            name,
            kind,
            detail,
            size: meta.len(),
        });
    }
    entries.sort_by_cached_key(|e| (e.kind != Kind::Directory, e.name.to_lowercase()));
    Ok(entries)
}

pub fn photo(path: &Path, w: u32, h: u32) -> image::ImageResult<SharedPixelBuffer<Rgb8Pixel>> {
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(16000);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation().ok();
    let mut image = image::DynamicImage::from_decoder(decoder)?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    if image.width() > w || image.height() > h {
        image = image.thumbnail(w, h)
    }
    let rgb = image.to_rgb8();
    Ok(SharedPixelBuffer::clone_from_slice(
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_have_places_of_their_own_while_they_fit() {
        let drive = |number: usize| (format!("Stick {number}"), PathBuf::from("/media/tv"));
        let named = |count: usize| {
            let (places, _, usb) = places(Vec::new(), (0..count).map(drive).collect());
            assert!(places.len() <= PLACES && usb <= places.len());
            let names = places[usb..].iter().map(|(name, _)| name);
            names.filter(|name| name.starts_with("Stick")).count()
        };
        assert_eq!([0, 1, 2, 9].map(named), [0, 1, 2, 0]);
    }

    #[test]
    fn partitions_come_before_usb_and_share_a_row_without_room() {
        let own = |count: usize| {
            let part = r#"{"path": "/dev/sda1", "type": "part", "size": "9G", "fstype": "ntfs"}"#;
            let parts = vec![part; count].join(",");
            let json = r#"{"blockdevices": [{"path": "/dev/sda", "children": [PARTS]}]}"#;
            usb::partitions(&json.replace("PARTS", &parts), Path::new(usb::PARTITIONS))
        };
        let stick = || vec![("Stick".to_owned(), PathBuf::from("/media/tv"))];
        let (places, first, usb) = super::places(own(1), stick());
        assert_eq!(places[first].0, "NTFS\n9 GB");
        assert_eq!(places[first].1, Path::new("/run/pctv/sda1"));
        assert_eq!((usb, &*places[usb].0), (first + 1, "Stick"));
        let (places, first, usb) = super::places(own(4), stick());
        assert_eq!((first, places.len()), (usb, usb + 1));
        assert_eq!(places[usb - 1].1, Path::new(usb::PARTITIONS));
    }

    #[test]
    fn folders_first_hidden_files_skipped_and_extensions_case_insensitive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        fs::create_dir(path.join("Zima")).unwrap();
        for file in ["Kavárna.JPG", "a.Mp4", ".skrytý.png", "text.txt"] {
            fs::write(path.join(file), []).unwrap();
        }
        let entries = read(path).unwrap();
        assert_eq!(
            entries.iter().map(|e| e.kind).collect::<Vec<_>>(),
            [Kind::Directory, Kind::Video, Kind::Photo, Kind::Other]
        );
        assert!(photo(&entries[2].path, 320, 192).is_err());
        assert!(read(&path.join("missing")).is_err());
    }
}
