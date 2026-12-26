//! Share native XRGB frames between Xvfb and the host X11 server. The child
//! has no input region. Slint continues to handle all keyboard and pointer events.
use super::{Result, Size, display::Display};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::ComponentHandle;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        shape::{ConnectionExt as _, SK, SO},
        shm::ConnectionExt as _,
        xproto::*,
    },
    rust_connection::RustConnection,
};

pub(crate) fn parent(window: &impl ComponentHandle) -> Option<Window> {
    let handle = window.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => h.window.try_into().ok(),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

pub(super) struct Presentation {
    pub(super) parent: Option<Window>,
    surface: Option<Surface>,
}

impl Presentation {
    pub fn new(parent: Option<Window>) -> Self {
        Self {
            parent,
            surface: None,
        }
    }

    pub fn hide(&mut self) -> bool {
        let Some(s) = &mut self.surface else {
            return false;
        };
        if !s.visible {
            return false;
        }
        s.visible = false;
        let _ = s.host.unmap_window(s.window);
        let _ = s.host.flush();
        true
    }

    pub fn exposed(&self) -> bool {
        let Some(s) = &self.surface else { return false };
        let mut redraw = false;
        while let Ok(Some(event)) = s.host.poll_for_event() {
            redraw |= matches!(event, Event::Expose(_));
        }
        redraw && s.visible
    }

    pub fn present(&mut self, display: &Display, size: Size) -> bool {
        let Some(parent) = self.parent else {
            return false;
        };
        let result = (|| -> Result<()> {
            // The hole for the frame readout is cut when the surface is made.
            if self
                .surface
                .as_ref()
                .is_some_and(|s| s.size != size || s.readout != crate::fps_on())
            {
                self.release(display);
            }
            if self.surface.is_none() {
                self.surface = Some(Surface::new(parent, display, size)?);
            }
            self.surface.as_mut().unwrap().draw(display)
        })();
        if let Err(e) = result {
            eprintln!("Using Slint for Chrome frames: {e}");
            self.release(display);
            self.parent = None;
            return false;
        }
        true
    }

    fn release(&mut self, display: &Display) {
        if let Some(s) = self.surface.take() {
            let _ = display.connection.shm_detach(s.source);
            // Dropping the dedicated host connection releases its child and segment.
        }
    }
}

struct Surface {
    host: RustConnection,
    window: Window,
    gc: Gcontext,
    size: Size,
    source: u32,
    dest: u32,
    visible: bool,
    /// Made with the hole for the frame readout.
    readout: bool,
}

impl Surface {
    fn new(parent: Window, display: &Display, size: Size) -> Result<Self> {
        let (host, screen) = x11rb::connect(None)?;
        let screen = &host.setup().roots[screen];
        let visual = screen
            .allowed_depths
            .iter()
            .flat_map(|d| &d.visuals)
            .find(|v| v.visual_id == screen.root_visual)
            .ok_or("missing visual")?;
        if screen.root_depth != 24
            || (visual.red_mask, visual.green_mask, visual.blue_mask) != (0xff0000, 0xff00, 0xff)
        {
            return Err("unsupported host pixel format".into());
        }
        let window = host.generate_id()?;
        let gc = host.generate_id()?;
        let Size { width, height } = size;
        host.create_window(
            24,
            window,
            parent,
            0,
            0,
            width,
            height,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &CreateWindowAux::new()
                .colormap(screen.default_colormap)
                .border_pixel(0)
                .event_mask(EventMask::EXPOSURE),
        )?
        .check()?;
        host.shape_rectangles(
            SO::SET,
            SK::INPUT,
            ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )?
        .check()?;
        if crate::fps_on() {
            // Leave the corner with the frame readout uncovered.
            let scale = (f32::from(width) / 1920.).min(f32::from(height) / 1080.);
            let (w, h) = ((400. * scale) as u16, (64. * scale) as u16);
            let visible = [
                Rectangle {
                    x: w as i16,
                    y: 0,
                    width: width.saturating_sub(w),
                    height: h,
                },
                Rectangle {
                    x: 0,
                    y: h as i16,
                    width,
                    height: height.saturating_sub(h),
                },
            ];
            host.shape_rectangles(
                SO::SET,
                SK::BOUNDING,
                ClipOrdering::UNSORTED,
                window,
                0,
                0,
                &visible,
            )?
            .check()?;
        }
        host.create_gc(gc, window, &CreateGCAux::new())?.check()?;
        let source = display.connection.generate_id()?;
        let dest = host.generate_id()?;
        let bytes = u32::from(width) * u32::from(height) * 4;
        let fd = host.shm_create_segment(dest, bytes, false)?.reply()?.shm_fd;
        display
            .connection
            .shm_attach_fd(source, fd, false)?
            .check()?;
        Ok(Self {
            host,
            window,
            gc,
            size,
            source,
            dest,
            visible: false,
            readout: crate::fps_on(),
        })
    }

    fn draw(&mut self, display: &Display) -> Result<()> {
        let Size { width, height } = self.size;
        let format = ImageFormat::Z_PIXMAP.into();
        let reply = display
            .connection
            .shm_get_image(
                display.root,
                0,
                0,
                width,
                height,
                u32::MAX,
                format,
                self.source,
                0,
            )?
            .reply()?;
        if reply.depth != 24 {
            return Err("unsupported Chrome depth".into());
        }
        if !self.visible {
            self.host.map_window(self.window)?.check()?;
            self.visible = true;
        }
        // Wait until the host has consumed this segment before Xvfb reuses it.
        self.host
            .shm_put_image(
                self.window,
                self.gc,
                width,
                height,
                0,
                0,
                width,
                height,
                0,
                0,
                24,
                format,
                false,
                self.dest,
                0,
            )?
            .check()?;
        Ok(())
    }
}
