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

/// The places to choose from, and which of them is the first USB one. `drives`
/// are the USB drives that PC TV mounted.
pub fn places(drives: Vec<(String, PathBuf)>) -> (Vec<(String, PathBuf)>, usize) {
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
    // The drives go first when there is not room for all.
    if drives.len() < room {
        add(&mut places, t("disks"), "/mnt");
    }
    let usb = places.len();
    if drives.is_empty() || drives.len() > room {
        add(&mut places, "USB", "/media");
    } else {
        places.extend(drives);
    }
    (places, usb)
}

pub fn read(path: &Path) -> io::Result<Vec<Entry>> {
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
            let (places, usb) = places((0..count).map(drive).collect());
            assert!(places.len() <= PLACES && usb <= places.len());
            let names = places[usb..].iter().map(|(name, _)| name);
            names.filter(|name| name.starts_with("Stick")).count()
        };
        assert_eq!([0, 1, 2, 9].map(named), [0, 1, 2, 0]);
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
