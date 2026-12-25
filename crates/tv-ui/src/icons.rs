//! Icons of favorite sites. Each is fetched once with wget, shrunk and kept in
//! the cache directory. A site without a usable icon keeps its letter tile.
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use tv_core::protocol::Website;

fn path(site: &Website) -> Option<PathBuf> {
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(root.join("pc-tv-port/icons").join(format!("{}.png", site.host())))
}

/// True once a fetch was tried, with or without success.
pub fn tried(site: &Website) -> bool {
    path(site).is_some_and(|file| file.exists())
}

pub fn load(site: &Website) -> Option<Image> {
    let picture = image::open(path(site)?).ok()?.to_rgba8();
    let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        picture.as_raw(),
        picture.width(),
        picture.height(),
    );
    Some(Image::from_rgba8(pixels))
}

/// Read at most `limit` bytes of an address. The address is http or https,
/// because every caller passes a `Website`.
fn download(site: &Website, limit: u64) -> Option<Vec<u8>> {
    let mut child = Command::new("wget")
        .args(["-q", "-T", "8", "-t", "1", "--max-redirect=5", "-O", "-"])
        // Some sites answer wget's own name with an error page.
        .args(["-U", "Mozilla/5.0 (X11; Linux x86_64) PC-TV", "--"])
        .arg(site.address())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut data = Vec::new();
    let read = child.stdout.take()?.take(limit).read_to_end(&mut data);
    let _ = child.kill();
    let _ = child.wait();
    (read.is_ok() && !data.is_empty()).then_some(data)
}

/// True when the address answers with anything at all.
pub fn answers(site: &Website) -> bool {
    download(site, 1024).is_some()
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let rest = &tag[tag.to_ascii_lowercase().find(&format!("{name}="))? + name.len() + 1..];
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
    match quote {
        Some(q) => rest[1..].split(q).next(),
        None => rest.split([' ', '>']).next(),
    }
}

/// Icon addresses named by a page, the large ones made for home screens first.
fn links(html: &str) -> Vec<&str> {
    let mut found: Vec<(u8, &str)> = html
        .split('<')
        .filter(|tag| tag.get(..4).is_some_and(|name| name.eq_ignore_ascii_case("link")))
        .filter_map(|tag| {
            let tag = tag.split('>').next()?;
            let rel = attribute(tag, "rel")?.to_ascii_lowercase();
            let href = attribute(tag, "href")?;
            let rank = if rel.contains("apple-touch-icon") {
                0
            } else if rel.split(' ').any(|word| word == "icon") {
                1
            } else {
                return None;
            };
            Some((rank, href))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, href)| href).collect()
}

/// Turn an icon file of any kind into a bitmap of at most 160 pixels.
pub(crate) fn bitmap(bytes: &[u8]) -> Option<image::RgbaImage> {
    let decoded = || {
        let mut reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        // The file comes from the network. Refuse one that unpacks to a huge picture.
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        reader.limits(limits);
        let picture = reader.decode().ok()?;
        // Shrink a large icon. A small one stays as it is, so its size can be judged.
        let large = picture.width() > 160 || picture.height() > 160;
        Some(if large { picture.thumbnail(160, 160) } else { picture }.to_rgba8())
    };
    decoded().or_else(|| drawn_by_chrome(bytes))
}

/// SVG, AVIF and whatever else the decoder above does not read: let Chrome
/// draw the file without a window and take its picture. Chrome is on every PC
/// TV and shows every format a site may use for its icon.
fn drawn_by_chrome(bytes: &[u8]) -> Option<image::RgbaImage> {
    let dir = tempfile::tempdir().ok()?;
    // An image element takes SVG only from a file named so. Other formats are
    // recognised by their content.
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_ascii_lowercase();
    let svg = head.contains("<svg");
    // An error page sent in place of the icon would come out as a broken picture.
    if !svg && (head.contains("<html") || head.contains("<!doctype")) {
        return None;
    }
    let name = if svg { "icon.svg" } else { "icon.bin" };
    std::fs::write(dir.path().join(name), bytes).ok()?;
    std::fs::write(
        dir.path().join("icon.html"),
        format!(
            "<body style='margin:0;background:transparent'>\
             <img src='{name}' style='width:160px;height:160px;object-fit:contain'>"
        ),
    )
    .ok()?;
    let shot = dir.path().join("icon.png");
    let mut chrome = Command::new("/usr/bin/google-chrome-stable")
        .args(["--headless", "--no-first-run", "--hide-scrollbars", "--disable-gpu"])
        .args(["--window-size=160,160", "--default-background-color=00000000"])
        .arg(format!("--user-data-dir={}", dir.path().join("profile").display()))
        .arg(format!("--screenshot={}", shot.display()))
        .arg(format!("file://{}", dir.path().join("icon.html").display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Chrome leaves by itself once the picture is written. Do not wait forever.
    for _ in 0..150 {
        if chrome.try_wait().ok()?.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = chrome.kill();
    let _ = chrome.wait();
    let picture = image::open(shot).ok()?.to_rgba8();
    // A file Chrome could not show leaves an empty picture.
    picture.pixels().any(|pixel| pixel[3] > 0).then_some(picture)
}

/// Fetch the site's icon into the cache. An empty file marks a failed try, so
/// a site without an icon is not asked again at every start.
pub fn fetch(site: &Website) -> Option<()> {
    let file = path(site)?;
    std::fs::create_dir_all(file.parent()?).ok()?;
    std::fs::write(&file, []).ok()?;
    // The favorite's own page first, then the site's front page. YouTube's
    // television page, for one, names no icon.
    let pages: Vec<_> = [Some(site.clone()), site.join("/")]
        .into_iter()
        .flatten()
        .filter_map(|page| download(&page, 512 * 1024))
        .map(|html| String::from_utf8_lossy(&html).into_owned())
        .collect();
    let candidates = pages
        .iter()
        .flat_map(|html| links(html))
        .chain(["/favicon.ico"])
        .filter_map(|href| site.join(&href.replace("&amp;", "&")));
    // The largest icon wins, since a small one is a smear on a television.
    // One that fills the tile ends the search. A site names a handful at most.
    let mut picture: Option<image::RgbaImage> = None;
    for address in candidates.take(8) {
        let Some(found) = download(&address, 2 * 1024 * 1024).and_then(|bytes| bitmap(&bytes))
        else {
            continue;
        };
        if picture.as_ref().is_none_or(|best| found.width() > best.width()) {
            picture = Some(found);
        }
        if picture.as_ref().is_some_and(|best| best.width() >= 160) {
            break;
        }
    }
    let picture = picture?;
    picture.save(&file).ok()
}

#[test]
fn finds_icons_best_first() {
    let html = r#"<head><LINK rel="icon" href="/small.png"><link href='https://cdn.example/big.png?a=1&amp;b=2' rel='apple-touch-icon'>
        <link rel=stylesheet href=/site.css><link rel="shortcut icon" href=/old.ico><lí></head>"#;
    assert_eq!(
        links(html),
        ["https://cdn.example/big.png?a=1&amp;b=2", "/small.png", "/old.ico"]
    );
}

#[test]
#[ignore = "Needs wget and the network. Fetches the icon of PC_TV_TEST_SITE"]
fn fetches_an_icon() {
    let cache = tempfile::tempdir().unwrap();
    // SAFETY: this ignored test runs alone, nothing else reads the variable meanwhile.
    unsafe { std::env::set_var("XDG_CACHE_HOME", cache.path()) };
    let site = Website::parse(&std::env::var("PC_TV_TEST_SITE").unwrap()).unwrap();
    let fetched = fetch(&site).is_some();
    let size = load(&site).map(|icon| icon.size());
    println!("{}: fetched {fetched}, shown {size:?}", site.host());
    assert!(tried(&site));
}
