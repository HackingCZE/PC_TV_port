//! The first picture after X starts: the logo with three dots that take turns,
//! drawn on the desktop itself, until the menu's window covers it. The menu
//! and its libraries may take many seconds to load from an old disk. This
//! program is small, so it is there at once.
use std::{error::Error, thread, time::Duration};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Arc, ChangeGCAux, ConnectionExt, CreateGCAux, ImageFormat};

/// `Logo` of ui/widgets.slint as the menu shows it at 1920x1080, on black.
const LOGO: &[u8] = include_bytes!("logo.png");
const DOTS: i16 = 3;
const DOT: u16 = 16;
const STEP: Duration = Duration::from_millis(350);
/// Two minutes. Dots that stand still then really mean that nothing happens.
const STEPS: usize = 340;

/// The logo as X takes it, four bytes for each pixel with blue first, and its size.
fn logo() -> Result<(Vec<u8>, u16, u16), png::DecodingError> {
    let mut png = png::Decoder::new(std::io::Cursor::new(LOGO)).read_info()?;
    let mut rgb = vec![0; png.output_buffer_size().unwrap_or_default()];
    let info = png.next_frame(&mut rgb)?;
    let pixels = rgb.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0], 0]);
    Ok((pixels.collect(), info.width as u16, info.height as u16))
}

pub fn show() -> Result<(), Box<dyn Error>> {
    let (logo, width, height) = logo()?;
    let (x, screen) = x11rb::connect(None)?;
    let screen = &x.setup().roots[screen];
    let (root, depth) = (screen.root, screen.root_depth);
    let gc = x.generate_id()?;
    x.create_gc(gc, root, &CreateGCAux::new())?;
    let mut size = (0, 0);
    for step in 0..STEPS {
        // The menu sets the screen's mode while this is shown.
        let now = x.get_geometry(root)?.reply()?;
        if size != (now.width, now.height) {
            size = (now.width, now.height);
            x.clear_area(false, root, 0, 0, 0, 0)?;
        }
        let left = (size.0 as i16 - width as i16) / 2;
        let top = (size.1 as i16 - height as i16) / 2;
        let (w, h) = (width, height);
        x.put_image(
            ImageFormat::Z_PIXMAP,
            root,
            gc,
            w,
            h,
            left,
            top,
            0,
            depth,
            &logo,
        )?;
        for dot in 0..DOTS {
            let on = step % DOTS as usize == dot as usize;
            let color = if on { 0x7cdab3 } else { 0x2a3a3f };
            x.change_gc(gc, &ChangeGCAux::new().foreground(color))?;
            let arc = Arc {
                x: size.0 as i16 / 2 + (2 * dot - DOTS + 1) * DOT as i16 - DOT as i16 / 2,
                y: top + height as i16 + 56,
                width: DOT,
                height: DOT,
                angle1: 0,
                angle2: 360 * 64,
            };
            x.poly_fill_arc(root, gc, &[arc])?;
        }
        x.flush()?;
        thread::sleep(STEP);
    }
    Ok(())
}

#[test]
fn the_logo_has_four_bytes_for_each_pixel() {
    let (pixels, width, height) = logo().unwrap();
    assert_eq!(height, 160);
    assert_eq!(pixels.len(), 4 * width as usize * height as usize);
}
