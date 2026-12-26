//! `pctv screenshot` and `pctv key`: the screen and the keyboard of the X
//! server the menu runs on, to see and control a real laptop over SSH.
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use std::io::{BufWriter, Write, stdout};
use x11rb::connection::Connection;
use x11rb::protocol::{xproto::*, xtest::ConnectionExt as _};
use x11rb::rust_connection::RustConnection;
use xkeysym::{Keysym, key};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// An SSH login has no DISPLAY. The TV session is the first X server.
fn connect() -> Result<(RustConnection, Window)> {
    let display = std::env::var("DISPLAY").unwrap_or_default();
    let display = if display.is_empty() { ":0" } else { &display };
    let (c, screen) = RustConnection::connect(Some(display))?;
    let root = c.setup().roots[screen].root;
    Ok((c, root))
}

/// Writes the whole screen to standard output as a PNG.
pub fn screenshot() -> Result<()> {
    let (c, root) = connect()?;
    let GetGeometryReply { width, height, .. } = c.get_geometry(root)?.reply()?;
    let image = c
        .get_image(ImageFormat::Z_PIXMAP, root, 0, 0, width, height, u32::MAX)?
        .reply()?;
    let pixels = image.data.as_chunks::<4>().0;
    if image.depth != 24 || pixels.len() != usize::from(width) * usize::from(height) {
        return Err("The screen does not use 24-bit colors".into());
    }
    let rgb: Vec<u8> = pixels.iter().flat_map(|&[b, g, r, _]| [r, g, b]).collect();
    let mut out = BufWriter::new(stdout().lock());
    PngEncoder::new(&mut out).write_image(
        &rgb,
        width.into(),
        height.into(),
        ExtendedColorType::Rgb8,
    )?;
    Ok(out.flush()?)
}

fn symbol(name: &str) -> Option<u32> {
    Some(match name {
        "up" => key::Up,
        "down" => key::Down,
        "left" => key::Left,
        "right" => key::Right,
        "ok" => key::Return,
        "back" => key::Escape,
        "home" => key::Home,
        "delete" => key::BackSpace,
        _ => {
            let mut chars = name.chars();
            let c = chars.next().filter(|c| !c.is_control())?;
            chars.next().is_none().then(|| Keysym::from_char(c).raw())?
        }
    })
}

/// Presses the named keys in the focused window, or none if one is unknown.
// ponytail: only characters the laptop's own keyboard layout has. `Input` in
// chrome/input.rs adds Czech ones, but to a display of its own.
pub fn press(names: &[&str]) -> Result<()> {
    press_on(&connect()?.0, names)
}

/// The same over a connection that is there, for the phone's keys.
pub fn press_on(c: &RustConnection, names: &[&str]) -> Result<()> {
    let codes = c.setup().min_keycode..=c.setup().max_keycode;
    let map = c
        .get_keyboard_mapping(*codes.start(), codes.len() as u8)?
        .reply()?;
    // The key that types a symbol and whether it needs Shift.
    let find = |symbol: u32| {
        map.keysyms
            .chunks(map.keysyms_per_keycode.into())
            .zip(codes.clone())
            .find_map(|(symbols, code)| {
                let level = symbols.iter().take(2).position(|s| *s == symbol)?;
                Some((code, level == 1))
            })
    };
    let mut keys = Vec::new();
    for name in names {
        keys.push(
            symbol(name)
                .and_then(find)
                .ok_or_else(|| format!("No key for {name}"))?,
        );
    }
    let send =
        |kind, code| -> Result<()> { Ok(c.xtest_fake_input(kind, code, 0, 0, 0, 0, 0)?.check()?) };
    let shift = find(key::Shift_L).map(|(code, _)| code);
    for (code, upper) in keys {
        let shift = shift.filter(|_| upper);
        if let Some(shift) = shift {
            send(KEY_PRESS_EVENT, shift)?;
        }
        send(KEY_PRESS_EVENT, code)?;
        send(KEY_RELEASE_EVENT, code)?;
        if let Some(shift) = shift {
            send(KEY_RELEASE_EVENT, shift)?;
        }
    }
    Ok(())
}

#[test]
fn keys_have_names_or_are_single_characters() {
    assert_eq!(symbol("ok"), Some(key::Return));
    assert_eq!(symbol("delete"), Some(key::BackSpace));
    assert_eq!(symbol("a"), Some(key::a));
    assert_eq!(symbol("č"), Some(key::ccaron));
    for name in ["", "enter", "ab", "\n"] {
        assert_eq!(symbol(name), None);
    }
}
