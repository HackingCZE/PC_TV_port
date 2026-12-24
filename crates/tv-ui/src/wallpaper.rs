//! The wallpapers at the size they are shown. The scenes are 1920x1080 and the
//! software renderer scales with nearest neighbour, which looks jagged. So each
//! scene is scaled once per size, on a thread of its own, and then only copied.
use crate::{MenuWindow, Ui};
use image::{
    ImageBuffer, Rgb,
    imageops::{self, FilterType},
};
use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer};
use std::{cell::RefCell, thread};

type Pixels = SharedPixelBuffer<Rgb8Pixel>;

/// The scene behind a page and the three small ones in Settings → Appearance.
/// More of them on the screen at a time would push each other out forever.
const KEPT: usize = 4;

#[derive(Default)]
struct Scaled {
    /// Scene, width and picture. The one asked for last is at the end.
    kept: Vec<(i32, i32, Image)>,
    /// One is scaled at a time, so dragging a window's border starts no crowd.
    busy: bool,
}

impl Scaled {
    fn find(&mut self, scene: i32, width: i32) -> Option<Image> {
        let found = self
            .kept
            .iter()
            .position(|(s, w, _)| (*s, *w) == (scene, width))?;
        let entry = self.kept.remove(found);
        let picture = entry.2.clone();
        self.kept.push(entry);
        Some(picture)
    }

    fn keep(&mut self, scene: i32, width: i32, picture: Image) {
        if self.kept.len() == KEPT {
            self.kept.remove(0);
        }
        self.kept.push((scene, width, picture));
    }
}

thread_local! {
    static SCALED: RefCell<Scaled> = RefCell::default();
}

/// `scene` at `width` pixels, in its own proportions.
fn scale(scene: &Pixels, width: u32) -> Option<Pixels> {
    let (w, h) = (scene.width(), scene.height());
    let height = (width as f32 * h as f32 / w as f32).round() as u32;
    let picture = ImageBuffer::<Rgb<u8>, _>::from_raw(w, h, scene.as_bytes())?;
    let picture = imageops::resize(&picture, width, height.max(1), FilterType::CatmullRom);
    Some(Pixels::clone_from_slice(
        picture.as_raw(),
        picture.width(),
        picture.height(),
    ))
}

/// Gives wallpaper.slint a scene at the width it asks for. Until that is
/// scaled it gets the original back, and a changed `scaled-count` makes it ask
/// again.
pub fn attach(window: &MenuWindow) {
    let weak = window.as_weak();
    window
        .global::<Ui>()
        .on_scaled(move |original, scene, width, _| {
            SCALED.with_borrow_mut(|scaled| {
                if width <= 0 || width == original.size().width as i32 {
                    return original;
                }
                if let Some(picture) = scaled.find(scene, width) {
                    return picture;
                }
                if scaled.busy {
                    return original;
                }
                let Some(pixels) = original.to_rgb8() else {
                    return original;
                };
                scaled.busy = true;
                let weak = weak.clone();
                thread::spawn(move || {
                    let picture = scale(&pixels, width as u32);
                    let _ = weak.upgrade_in_event_loop(move |window| {
                        SCALED.with_borrow_mut(|scaled| {
                            scaled.busy = false;
                            if let Some(picture) = picture {
                                scaled.keep(scene, width, Image::from_rgb8(picture));
                            }
                        });
                        let ui = window.global::<Ui>();
                        ui.set_scaled_count(ui.get_scaled_count() + 1);
                    });
                });
                original
            })
        });
}
