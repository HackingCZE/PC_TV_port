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

/// The scene behind a page and the three small ones in Settings → Background and colors.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn moonrise() -> Pixels {
        let file = std::path::Path::new("ui/scenes/moonrise.png");
        Image::load_from_path(file).unwrap().to_rgb8().unwrap()
    }

    #[test]
    fn wallpaper_keeps_its_shape_at_every_size() {
        let scene = moonrise();
        for (width, height) in [(3840, 2160), (2560, 1440), (1365, 768), (294, 165)] {
            let picture = scale(&scene, width).unwrap();
            assert_eq!((picture.width(), picture.height()), (width, height));
        }
    }

    #[test]
    fn wallpaper_edges_are_blended() {
        // Black beside white. Nearest neighbour would give only those two.
        let edge: Vec<u8> = [0, 0, 255, 255].iter().flat_map(|&v| [v; 3]).collect();
        let picture = scale(&Pixels::clone_from_slice(&edge, 4, 1), 12).unwrap();
        let row = &picture.as_slice()[..12];
        assert_eq!((row[0].r, row[11].r), (0, 255));
        assert!(row.iter().any(|p| (64..192).contains(&p.r)));
        assert!(row.is_sorted_by_key(|p| p.r));
    }

    #[test]
    fn wallpaper_sizes_in_use_are_kept() {
        let mut scaled = Scaled::default();
        let picture = |width| Image::from_rgb8(Pixels::new(width, 1));
        scaled.keep(0, 100, picture(100));
        for scene in 0..3 {
            scaled.keep(scene, 10, picture(10));
        }
        // Asked for again, the oldest outlives the next ones.
        assert_eq!(scaled.find(0, 100).unwrap().size().width, 100);
        scaled.keep(1, 100, picture(100));
        assert!(scaled.find(0, 100).is_some() && scaled.find(1, 100).is_some());
        assert!(scaled.find(0, 10).is_none() && scaled.find(2, 10).is_some());
        assert_eq!(scaled.kept.len(), KEPT);
    }

    #[test]
    fn wallpaper_shows_the_original_until_a_scaled_one_is_there() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(true).unwrap();
        let ui = menu.global::<Ui>();
        let ask = |width| {
            let original = Image::from_rgb8(Pixels::new(1920, 1080));
            ui.invoke_scaled(original, 0, width, 0).size().width
        };
        assert_eq!(ask(1920), 1920);
        assert_eq!(ask(3840), 1920);
        let scaled = Image::from_rgb8(Pixels::new(3840, 2160));
        SCALED.with_borrow_mut(|s| s.keep(0, 3840, scaled));
        assert_eq!(ask(3840), 3840);
    }
}
