//! The X server that the menu and the apps share: whose window is whose, which
//! one is in front, the Home key and a held Back while that is an app, and the
//! phone's keys and pointer for it. Without X, as under Wayland, none of this
//! works and the apps are only started and ended.
use crate::{MenuWindow, Ui};
use slint::ComponentHandle;
use std::sync::OnceLock;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xinput::{self, ConnectionExt as _, Device, XIEventMask};
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Home on a keyboard, and what many TV remotes send for it.
const HOME: [u32; 2] = [xkeysym::key::Home, 0x1008_ff18];

/// Escape and Back are 1 and 158 in the kernel, and X adds 8 to every code
/// whatever the keyboard layout. The phone's Back is Escape.
const BACK: [u32; 2] = [1 + 8, 158 + 8];

/// Whether Back has gone down or up. This only tells of the key, which the app
/// in front gets all the same, also one that has taken the whole keyboard.
fn back(event: &Event) -> Option<bool> {
    let (key, down) = match event {
        Event::XinputRawKeyPress(key) => (key, true),
        Event::XinputRawKeyRelease(key) => (key, false),
        _ => return None,
    };
    BACK.contains(&key.detail).then_some(down)
}

pub struct Desk {
    c: RustConnection,
    root: Window,
    clients: Atom,
    active: Atom,
    protocols: Atom,
    delete: Atom,
}

static DESK: OnceLock<Option<Desk>> = OnceLock::new();

/// The connection, once an app was started.
pub fn get() -> Option<&'static Desk> {
    DESK.get()?.as_ref()
}

/// Connects, before the first app starts. Tests leave the screen alone.
pub fn connect(menu: &slint::Weak<MenuWindow>) {
    if cfg!(test) || DESK.get().is_some() {
        return;
    }
    let desk = Desk::open(None);
    if let Err(error) = &desk {
        eprintln!("No control over the windows of apps: {error}");
    }
    let Some(desk) = DESK.get_or_init(|| desk.ok()) else {
        return;
    };
    let menu = menu.clone();
    std::thread::spawn(move || {
        while let Ok(event) = desk.c.wait_for_event() {
            let sent = if desk.home_pressed(&event) {
                menu.upgrade_in_event_loop(|menu| super::home(&menu))
            } else if desk.windows_changed(&event) {
                menu.upgrade_in_event_loop(|menu| super::appeared(&menu))
            } else if let Some(down) = back(&event) {
                menu.upgrade_in_event_loop(move |menu| menu.global::<Ui>().invoke_app_back(down))
            } else {
                Ok(())
            };
            if sent.is_err() {
                break;
            }
        }
    });
}

/// The process that started `pid`, the second field after the name in brackets.
fn parent(pid: i32) -> Option<i32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

/// Whether `pid` is `ancestor` or was started by it, however far down. The
/// processes in Flatpak's sandbox are such ones too, seen from out here.
pub fn descends(mut pid: i32, ancestor: i32) -> bool {
    for _ in 0..64 {
        if pid == ancestor {
            return true;
        }
        match parent(pid) {
            Some(next) if next > 1 => pid = next,
            _ => return false,
        }
    }
    false
}

impl Desk {
    fn open(display: Option<&str>) -> Result<Self> {
        let (c, screen) = RustConnection::connect(display)?;
        let root = c.setup().roots[screen].root;
        let atom = |name: &[u8]| -> Result<Atom> { Ok(c.intern_atom(false, name)?.reply()?.atom) };
        let clients = atom(b"_NET_CLIENT_LIST")?;
        let active = atom(b"_NET_ACTIVE_WINDOW")?;
        let protocols = atom(b"WM_PROTOCOLS")?;
        let delete = atom(b"WM_DELETE_WINDOW")?;
        let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        c.change_window_attributes(root, &watch)?.check()?;
        // From 2.1 on it tells of keys while an app has taken the keyboard.
        c.xinput_xi_query_version(2, 1)?.reply()?;
        Ok(Self {
            c,
            root,
            clients,
            active,
            protocols,
            delete,
        })
    }

    /// Only the keys that `grab` asked for come here.
    fn home_pressed(&self, event: &Event) -> bool {
        matches!(event, Event::KeyPress(_))
    }

    fn windows_changed(&self, event: &Event) -> bool {
        matches!(event, Event::PropertyNotify(change) if change.atom == self.clients)
    }

    fn values(&self, window: Window, property: Atom, kind: AtomEnum) -> Vec<u32> {
        let reply = self.c.get_property(false, window, property, kind, 0, 1024);
        let Ok(Ok(reply)) = reply.map(|cookie| cookie.reply()) else {
            return Vec::new();
        };
        reply.value32().into_iter().flatten().collect()
    }

    /// The process that opened a window, as the X server knows it. What the
    /// window says itself is the number inside the sandbox.
    pub fn owner(&self, window: Window) -> Option<i32> {
        let spec = ClientIdSpec {
            client: window,
            mask: ClientIdMask::LOCAL_CLIENT_PID,
        };
        let reply = self.c.res_query_client_ids(&[spec]).ok()?.reply().ok()?;
        let pid = *reply.ids.first()?.value.first()?;
        pid.try_into().ok()
    }

    /// The windows of a program and of all it has started.
    pub fn windows(&self, pid: i32) -> Vec<Window> {
        let mut windows = self.values(self.root, self.clients, AtomEnum::WINDOW);
        windows.retain(|window| {
            self.owner(*window)
                .is_some_and(|owner| descends(owner, pid))
        });
        windows
    }

    /// The window that has the keyboard, if it is one of the list.
    pub fn active(&self) -> Option<Window> {
        let active = self.values(self.root, self.active, AtomEnum::WINDOW);
        active.first().copied().filter(|window| *window != 0)
    }

    /// Whether Back is down at this moment.
    pub fn back_down(&self) -> bool {
        let reply = self.c.query_keymap().map(|cookie| cookie.reply());
        let down = |keys: [u8; 32], key: u32| keys[key as usize / 8] >> (key % 8) & 1 == 1;
        matches!(reply, Ok(Ok(reply)) if BACK.iter().any(|key| down(reply.keys, *key)))
    }

    pub fn pointer(&self) -> Option<(i16, i16)> {
        let reply = self.c.query_pointer(self.root).ok()?.reply().ok()?;
        Some((reply.root_x, reply.root_y))
    }

    /// Gives the keyboard to a window that the window manager does not handle.
    pub fn focus(&self, window: Window) {
        let (back, now) = (InputFocus::POINTER_ROOT, x11rb::CURRENT_TIME);
        let _ = self.c.set_input_focus(back, window, now);
        let _ = self.c.flush();
    }

    fn send(&self, to: Window, mask: EventMask, message: ClientMessageEvent) -> Result<()> {
        self.c.send_event(false, to, mask, message)?;
        Ok(self.c.flush()?)
    }

    /// Asks the window manager to bring a window to the front, as a taskbar
    /// does (2), which it does not take for a window that pushes itself forward.
    pub fn raise(&self, window: Window) {
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let message = ClientMessageEvent::new(32, window, self.active, [2, 0, 0, 0, 0]);
        let _ = self.send(self.root, mask, message);
    }

    /// Does what the close button of a window does. False if it has none.
    pub fn close(&self, window: Window) -> bool {
        self.values(window, self.protocols, AtomEnum::ATOM)
            .contains(&self.delete)
            && {
                let message =
                    ClientMessageEvent::new(32, window, self.protocols, [self.delete, 0, 0, 0, 0]);
                self.send(window, EventMask::NO_EVENT, message).is_ok()
            }
    }

    /// Takes the Home key for PC TV and follows Back, or leaves both to the
    /// window in front again.
    pub fn grab(&self, on: bool) -> Result<()> {
        let first = self.c.setup().min_keycode;
        let count = self.c.setup().max_keycode - first + 1;
        let map = self.c.get_keyboard_mapping(first, count)?.reply()?;
        let keys = map.keysyms.chunks(map.keysyms_per_keycode.max(1).into());
        for (code, _) in (first..=u8::MAX)
            .zip(keys)
            .filter(|(_, key)| HOME.contains(&key[0]))
        {
            if on {
                let mode = GrabMode::ASYNC;
                self.c
                    .grab_key(false, self.root, ModMask::ANY, code, mode, mode)?;
            } else {
                self.c.ungrab_key(code, self.root, ModMask::ANY)?;
            }
        }
        let keys = XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE;
        let mask = xinput::EventMask {
            deviceid: Device::ALL_MASTER.into(),
            mask: vec![if on { keys } else { XIEventMask::default() }],
        };
        self.c.xinput_xi_select_events(self.root, &[mask])?;
        Ok(self.c.flush()?)
    }

    /// Presses a key of the phone in the window in front.
    pub fn press(&self, name: &str) {
        // Such as a letter that the keyboard layout does not have.
        if let Err(error) = crate::developer::screen::press_on(&self.c, &[name]) {
            eprintln!("Key for an app: {error}");
        }
    }

    pub fn motion(&self, x: i16, y: i16) -> Result<()> {
        // The 1 makes it a distance and not a place.
        self.c
            .xtest_fake_input(MOTION_NOTIFY_EVENT, 1, 0, x11rb::NONE, x, y, 0)?;
        Ok(self.c.flush()?)
    }

    /// Button 1 is a click, 4 and 5 turn the wheel up and down.
    pub fn click(&self, button: u8) -> Result<()> {
        for kind in [BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT] {
            self.c
                .xtest_fake_input(kind, button, 0, x11rb::NONE, 0, 0, 0)?;
        }
        Ok(self.c.flush()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use x11rb::wrapper::ConnectionExt as _;

    #[test]
    fn what_a_program_starts_belongs_to_it() {
        let me = std::process::id() as i32;
        let mut child = Command::new("sleep").arg("60").spawn().unwrap();
        let pid = child.id() as i32;
        assert!(descends(pid, pid) && descends(pid, me));
        assert!(!descends(me, pid) && !descends(1, me) && !descends(i32::MAX, me));
        child.kill().unwrap();
        child.wait().unwrap();
    }

    struct Server(Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Against a real X server, without a window manager, whose list of windows
    /// is made here.
    #[test]
    fn home_comes_back_and_windows_are_told_apart() {
        let spawned = Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                "640x480x24",
                "-nolisten",
                "tcp",
                "-ac",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut server) = spawned.map(Server) else {
            return eprintln!("Xvfb is not installed, nothing was tested");
        };
        let mut number = String::new();
        BufReader::new(server.0.stdout.take().unwrap())
            .read_line(&mut number)
            .unwrap();
        let display = format!(":{}", number.trim());
        let desk = Desk::open(Some(&display)).unwrap();

        let (app, screen) = RustConnection::connect(Some(&display)).unwrap();
        let root = app.setup().roots[screen].root;
        let window = app.generate_id().unwrap();
        let aux = CreateWindowAux::new();
        app.create_window(
            0,
            window,
            root,
            0,
            0,
            9,
            9,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &aux,
        )
        .unwrap()
        .check()
        .unwrap();
        let change = |to, property, kind, values: &[u32]| {
            let done = app.change_property32(PropMode::REPLACE, to, property, kind, values);
            done.unwrap().check().unwrap();
        };
        change(root, desk.clients, AtomEnum::WINDOW, &[window]);
        assert!(desk.windows_changed(&desk.c.wait_for_event().unwrap()));
        let me = std::process::id() as i32;
        assert_eq!(desk.windows(me), [window]);
        assert!(desk.windows(i32::MAX).is_empty());

        // A window without a close button, and then with one.
        assert!(!desk.close(window));
        change(window, desk.protocols, AtomEnum::ATOM, &[desk.delete]);
        assert!(desk.close(window));
        let Event::ClientMessage(message) = app.wait_for_event().unwrap() else {
            panic!("no message to close");
        };
        assert_eq!(message.data.as_data32()[0], desk.delete);

        // Home comes here while it is grabbed, other keys never do.
        let pressed = |on: bool| {
            desk.grab(on).unwrap();
            for name in ["down", "home"] {
                crate::developer::screen::press_on(&app, &[name]).unwrap();
            }
            desk.c.get_input_focus().unwrap().reply().unwrap();
            let events = std::iter::from_fn(|| desk.c.poll_for_event().unwrap());
            events.filter(|event| desk.home_pressed(event)).count()
        };
        assert_eq!([pressed(true), pressed(false)], [1, 0]);

        // Back only tells that it was pressed, also while the app has taken the
        // whole keyboard.
        let mode = GrabMode::ASYNC;
        let taken = app.grab_keyboard(false, root, x11rb::CURRENT_TIME, mode, mode);
        assert_eq!(taken.unwrap().reply().unwrap().status, GrabStatus::SUCCESS);
        let followed = |on: bool| {
            desk.grab(on).unwrap();
            for name in ["down", "back"] {
                crate::developer::screen::press_on(&app, &[name]).unwrap();
            }
            desk.c.get_input_focus().unwrap().reply().unwrap();
            let events = std::iter::from_fn(|| desk.c.poll_for_event().unwrap());
            events.filter_map(|event| back(&event)).collect::<Vec<_>>()
        };
        for kind in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
            app.xtest_fake_input(kind, BACK[0] as u8, 0, 0, 0, 0, 0)
                .unwrap()
                .check()
                .unwrap();
            assert_eq!(desk.back_down(), kind == KEY_PRESS_EVENT);
        }
        assert_eq!(followed(true), [true, false]);
        assert!(followed(false).is_empty());

        let place = || app.query_pointer(root).unwrap().reply().unwrap().root_x;
        let before = place();
        desk.motion(30, 0).unwrap();
        desk.click(1).unwrap();
        desk.c.get_input_focus().unwrap().reply().unwrap();
        assert!(place() > before);
    }
}
