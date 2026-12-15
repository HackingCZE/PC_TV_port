use super::{Pixels, Process, Result, Size};
use crate::i18n::t;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use x11rb::connection::Connection;
use x11rb::protocol::{
    Event,
    damage::{ConnectionExt as _, ReportLevel},
    xproto::*,
};
use x11rb::rust_connection::{DefaultStream, RustConnection};

#[derive(Default)]
pub(super) struct Windows {
    pub open: Vec<Window>,
    fullscreen: std::collections::HashSet<Window>,
    pub pending: Option<Window>,
}

impl Windows {
    pub fn is_fullscreen(&self) -> bool {
        self.open
            .last()
            .is_some_and(|id| self.fullscreen.contains(id))
    }

    fn reject(c: &RustConnection, window: Window) -> Result<()> {
        let atom = |name: &[u8]| -> Result<Atom> { Ok(c.intern_atom(false, name)?.reply()?.atom) };
        let message = ClientMessageEvent::new(
            32,
            window,
            atom(b"WM_PROTOCOLS")?,
            [atom(b"WM_DELETE_WINDOW")?, x11rb::CURRENT_TIME, 0, 0, 0],
        );
        c.send_event(false, window, EventMask::NO_EVENT, message)?;
        Ok(())
    }

    pub fn answer(&mut self, c: &RustConnection, window: Window, allow: bool) -> Result<()> {
        if self.pending != Some(window) {
            return Ok(());
        }
        self.pending = None;
        if allow {
            self.open.push(window);
            c.map_window(window)?;
        } else {
            Self::reject(c, window)?;
        }
        c.flush()?;
        Ok(())
    }

    fn request(&mut self, c: &RustConnection, window: Window) -> Result<()> {
        let role = c.intern_atom(false, b"WM_WINDOW_ROLE")?.reply()?.atom;
        let Ok(value) = c
            .get_property(false, window, role, AtomEnum::ANY, 0, 64)?
            .reply()
        else {
            return Ok(());
        };
        // Chrome menus and file pickers are not new browser windows.
        if !matches!(value.value.as_slice(), b"browser" | b"pop-up") || self.open.contains(&window)
        {
            c.map_window(window)?;
        } else if self.open.is_empty() {
            self.open.push(window);
            c.map_window(window)?;
        } else if self.pending.is_none() {
            self.pending = Some(window);
        } else if self.pending != Some(window) {
            Self::reject(c, window)?;
        }
        Ok(())
    }

    fn remove(&mut self, c: &RustConnection, window: Window) -> Result<()> {
        if self.pending == Some(window) {
            self.pending = None;
        }
        let current = self.open.last() == Some(&window);
        self.fullscreen.remove(&window);
        self.open.retain(|&w| w != window);
        if current && let Some(&parent) = self.open.last() {
            c.set_input_focus(InputFocus::PARENT, parent, x11rb::CURRENT_TIME)?;
        }
        Ok(())
    }
}

pub(super) struct Display {
    pub connection: RustConnection,
    pub name: String,
    pub auth: tempfile::NamedTempFile,
    pub(super) root: Window,
    damage: u32,
    wm_state: Atom,
    wm_fullscreen: Atom,
    _server: Process,
}

impl Display {
    pub fn new() -> Result<Self> {
        // FamilyWild and an empty display number work with the private display below.
        // Only this instance and Chrome receive the private authority file.
        let mut auth = tempfile::NamedTempFile::new()?;
        let mut cookie = [0; 16];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut cookie)?;
        let scheme = b"MIT-MAGIC-COOKIE-1";
        auth.write_all(&u16::MAX.to_be_bytes())?;
        for bytes in [&[][..], &[], scheme, &cookie] {
            auth.write_all(&(bytes.len() as u16).to_be_bytes())?;
            auth.write_all(bytes)?;
        }
        // WSLg owns :0 on a filesystem socket but Xvfb would shadow it on
        // an abstract socket. Keep private displays out of the desktop range.
        let mut command = Command::new("Xvfb");
        let parent = std::process::id();
        // SAFETY: only async-signal-safe syscalls run between fork and exec.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getppid() as u32 != parent {
                    return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
                }
                Ok(())
            });
        }
        let mut server = Process(
            command
                .arg(format!(":{}", 100 + parent % 50000))
                .args([
                    "-displayfd",
                    "1",
                    "-screen",
                    "0",
                    &format!("{}x{}x24", Size::MAX.width, Size::MAX.height),
                    "-nolisten",
                    "tcp",
                    // WSLg mounts /tmp/.X11-unix read-only. Use Linux abstract sockets.
                    "-nolisten",
                    "unix",
                    "-noreset",
                    "-auth",
                ])
                .arg(auth.path())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| format!("Xvfb · {e}"))?,
        );
        let mut line = String::new();
        BufReader::new(server.0.stdout.take().unwrap()).read_line(&mut line)?;
        let number = line.trim().parse::<u16>()?;
        let addr = SocketAddr::from_abstract_name(format!("/tmp/.X11-unix/X{number}"))?;
        let socket = UnixStream::connect_addr(&addr)?;
        let (stream, _) = DefaultStream::from_unix_stream(socket)?;
        let connection = RustConnection::connect_to_stream_with_auth_info(
            stream,
            0,
            scheme.to_vec(),
            cookie.to_vec(),
        )?;
        let root = connection.setup().roots[0].root;
        connection
            .change_window_attributes(
                root,
                &ChangeWindowAttributesAux::new()
                    .event_mask(EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT),
            )?
            .check()?;
        connection.damage_query_version(1, 1)?.reply()?;
        let damage = connection.generate_id()?;
        connection
            .damage_create(damage, root, ReportLevel::NON_EMPTY)?
            .check()?;
        let wm_state = connection
            .intern_atom(false, b"_NET_WM_STATE")?
            .reply()?
            .atom;
        let wm_fullscreen = connection
            .intern_atom(false, b"_NET_WM_STATE_FULLSCREEN")?
            .reply()?
            .atom;
        Ok(Self {
            wm_state,
            wm_fullscreen,
            connection,
            name: format!(":{number}"),
            auth,
            root,
            damage,
            _server: server,
        })
    }

    fn fit(&self, window: Window, size: Size) -> Result<()> {
        self.connection.configure_window(
            window,
            &ConfigureWindowAux::new()
                .x(0)
                .y(0)
                .width(u32::from(size.width))
                .height(u32::from(size.height)),
        )?;
        Ok(())
    }

    pub fn resize(&self, size: Size, windows: &[Window]) -> Result<()> {
        use x11rb::protocol::randr::{ConnectionExt as _, ModeInfo, Rotation, SetConfig};
        let c = &self.connection;
        c.randr_query_version(1, 3)?.reply()?;
        let resources = c.randr_get_screen_resources_current(self.root)?.reply()?;
        let crtc = *resources.crtcs.first().ok_or("Xvfb CRTC")?;
        let output = *resources.outputs.first().ok_or("Xvfb output")?;
        let previous = c
            .randr_get_crtc_info(crtc, resources.config_timestamp)?
            .reply()?
            .mode;
        let Size { width, height } = size;
        let next = if let Some(mode) = resources
            .modes
            .iter()
            .find(|m| m.width == width && m.height == height)
        {
            mode.id
        } else {
            let name = format!("{width}x{height}");
            let mode = c
                .randr_create_mode(
                    self.root,
                    ModeInfo {
                        width,
                        height,
                        hsync_start: width,
                        hsync_end: width,
                        htotal: width,
                        vsync_start: height,
                        vsync_end: height,
                        vtotal: height,
                        dot_clock: u32::from(width) * u32::from(height) * 60,
                        name_len: name.len() as u16,
                        ..Default::default()
                    },
                    name.as_bytes(),
                )?
                .reply()?
                .mode;
            c.randr_add_output_mode(output, mode)?.check()?;
            mode
        };
        // Disable scanout before shrinking the framebuffer. All Chrome windows
        // share this display, including windows hidden by an active popup.
        let switch = |mode, outputs: &[u32]| -> Result<()> {
            let reply = c
                .randr_set_crtc_config(
                    crtc,
                    0,
                    resources.config_timestamp,
                    0,
                    0,
                    mode,
                    Rotation::ROTATE0,
                    outputs,
                )?
                .reply()?;
            if reply.status != SetConfig::SUCCESS {
                return Err(format!("RandR: {:?}", reply.status).into());
            }
            Ok(())
        };
        switch(0, &[])?;
        let mm = |px| (u32::from(px) * 254 / 1000).max(1);
        c.randr_set_screen_size(self.root, width, height, mm(width), mm(height))?
            .check()?;
        switch(next, &[output])?;
        // Release temporary modes rather than accumulating one per drag event.
        if previous != next
            && resources.modes.iter().any(|m| {
                m.id == previous && (m.width, m.height) != (Size::MAX.width, Size::MAX.height)
            })
        {
            c.randr_delete_output_mode(output, previous)?.check()?;
            c.randr_destroy_mode(previous)?.check()?;
        }
        for &window in windows {
            self.fit(window, size)?;
        }
        c.flush()?;
        Ok(())
    }

    pub fn changed(&self, started: &mut bool, windows: &mut Windows, size: Size) -> Result<bool> {
        let c = &self.connection;
        let mut dirty = false;
        while let Some(event) = c.poll_for_event()? {
            match event {
                Event::ClientMessage(m) if m.type_ == self.wm_state && m.format == 32 => {
                    let [action, first, second, ..] = m.data.as_data32();
                    if [first, second].contains(&self.wm_fullscreen)
                        && windows.open.contains(&m.window)
                    {
                        // EWMH _NET_WM_STATE: remove (0), add (1), toggle (2).
                        let enable = match action {
                            0 => false,
                            1 => true,
                            2 => !windows.fullscreen.contains(&m.window),
                            _ => continue,
                        };
                        if enable {
                            windows.fullscreen.insert(m.window);
                        } else {
                            windows.fullscreen.remove(&m.window);
                        }
                    }
                }
                Event::DamageNotify(_) => {
                    c.damage_subtract(self.damage, 0u32, 0u32)?;
                    dirty = true;
                }
                Event::ConfigureRequest(req) => {
                    c.configure_window(
                        req.window,
                        &ConfigureWindowAux::from_configure_request(&req),
                    )?;
                }
                Event::MapRequest(req) => windows.request(c, req.window)?,
                Event::DestroyNotify(e) => windows.remove(c, e.window)?,
                Event::UnmapNotify(e) => windows.remove(c, e.window)?,
                Event::MapNotify(map) if !map.override_redirect => {
                    let Ok(g) = c.get_geometry(map.window)?.reply() else {
                        continue;
                    };
                    if g.width < 100 || g.height < 100 {
                        continue;
                    }
                    if windows.open.contains(&map.window) {
                        self.fit(map.window, size)?;
                        *started = true;
                    }
                    c.set_input_focus(InputFocus::PARENT, map.window, x11rb::CURRENT_TIME)?;
                    dirty = true;
                }
                _ => {}
            }
        }
        c.flush()?;
        Ok(dirty)
    }

    pub fn capture(&self, size: Size) -> Result<Pixels> {
        let image = self
            .connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                0,
                0,
                size.width,
                size.height,
                u32::MAX,
            )?
            .reply()?;
        if image.data.len() != size.width as usize * size.height as usize * 4 {
            return Err(t("chrome.frame").into());
        }
        let mut frame =
            Pixels::clone_from_slice(&image.data, size.width.into(), size.height.into());
        for pixel in frame.make_mut_slice() {
            std::mem::swap(&mut pixel.r, &mut pixel.b);
            pixel.a = 255;
        }
        Ok(frame)
    }
}
