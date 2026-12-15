use super::{HEIGHT, Pixels, Process, Result, WIDTH};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::process::{Command, Stdio};
use x11rb::connection::Connection;
use x11rb::protocol::{
    Event,
    damage::{ConnectionExt as _, ReportLevel},
    xproto::*,
};
use x11rb::rust_connection::{DefaultStream, RustConnection};

pub(super) struct Display {
    pub connection: RustConnection,
    pub name: String,
    pub auth: tempfile::NamedTempFile,
    root: Window,
    damage: u32,
    _server: Process,
}

impl Display {
    pub fn new() -> Result<Self> {
        // FamilyWild and empty display number let Xvfb pick a free display using -displayfd.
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
        let mut server = Process(
            Command::new("Xvfb")
                .args([
                    "-displayfd",
                    "1",
                    "-screen",
                    "0",
                    &format!("{WIDTH}x{HEIGHT}x24"),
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
                &ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY),
            )?
            .check()?;
        connection.damage_query_version(1, 1)?.reply()?;
        let damage = connection.generate_id()?;
        connection
            .damage_create(damage, root, ReportLevel::NON_EMPTY)?
            .check()?;
        Ok(Self {
            connection,
            name: format!(":{number}"),
            auth,
            root,
            damage,
            _server: server,
        })
    }

    pub fn changed(&self, started: &mut bool) -> Result<bool> {
        let c = &self.connection;
        let mut dirty = false;
        while let Some(event) = c.poll_for_event()? {
            match event {
                Event::DamageNotify(_) => {
                    c.damage_subtract(self.damage, 0u32, 0u32)?;
                    dirty = true;
                }
                Event::MapNotify(map) if !map.override_redirect => {
                    let Ok(g) = c.get_geometry(map.window)?.reply() else {
                        continue;
                    };
                    if g.width < 100 || g.height < 100 {
                        continue;
                    }
                    if !*started {
                        c.configure_window(
                            map.window,
                            &ConfigureWindowAux::new()
                                .x(0)
                                .y(0)
                                .width(u32::from(WIDTH))
                                .height(u32::from(HEIGHT)),
                        )?;
                        *started = true;
                    }
                    c.set_input_focus(InputFocus::PARENT, map.window, x11rb::CURRENT_TIME)?;
                    dirty = true;
                }
                _ => {}
            }
        }
        if dirty {
            c.flush()?;
        }
        Ok(dirty)
    }

    pub fn capture(&self) -> Result<Pixels> {
        let image = self
            .connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                0,
                0,
                WIDTH,
                HEIGHT,
                u32::MAX,
            )?
            .reply()?;
        if image.data.len() != WIDTH as usize * HEIGHT as usize * 4 {
            return Err("Neznámý formát obrazu Xvfb".into());
        }
        let mut frame = Pixels::clone_from_slice(&image.data, WIDTH.into(), HEIGHT.into());
        for pixel in frame.make_mut_slice() {
            std::mem::swap(&mut pixel.r, &mut pixel.b);
            pixel.a = 255;
        }
        Ok(frame)
    }
}
