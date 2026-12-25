//! HDMI-CEC as a playback device: the TV remote's buttons, the TV choosing
//! our input and the answers the TV expects. Opcodes are from the kernel's
//! `include/uapi/linux/cec.h`. The kernel answers the address and name requests.
use crate::{MenuWindow, Ui, t};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};
use std::os::fd::AsRawFd;
use std::{fs::File, io, sync::Mutex, time::Duration};

/// Broadcast as a destination, Unregistered as a sender.
const BROADCAST: u8 = 0xf;

#[derive(Debug, PartialEq)]
pub enum Effect {
    /// Press and release this key in the menu.
    Press(Key),
    /// Transmit this frame.
    Reply(Vec<u8>),
    /// The TV switched to our input: wake the menu and broadcast this Active
    /// Source frame.
    Selected(Vec<u8>),
    Nothing,
}

pub struct Bus {
    /// Our logical address, 4 for the first playback device.
    pub la: u8,
    /// Our physical address from the TV's EDID, 0x1200 is 1.2.0.0.
    pub pa: u16,
    /// The TV shows our input.
    pub active: bool,
}

impl Bus {
    /// Handles one received frame: the sender in the high half of the first
    /// byte and the destination in the low half, then the opcode and operands.
    pub fn handle(&mut self, msg: &[u8]) -> Effect {
        // A poll is the first byte alone.
        let [header, op, ref operands @ ..] = *msg else {
            return Effect::Nothing;
        };
        let (from, to) = (header >> 4, header & 0xf);
        if to != self.la && to != BROADCAST {
            return Effect::Nothing;
        }
        match (op, operands) {
            // User Control Pressed. The TV keeps the volume buttons.
            (0x44, &[button, ..]) => Effect::Press(match button {
                0x00 | 0x2b => Key::Return, // Select, Enter
                0x01 => Key::UpArrow,
                0x02 => Key::DownArrow,
                0x03 => Key::LeftArrow,
                0x04 => Key::RightArrow,
                0x09 => Key::Home,                // Root Menu
                0x0d | 0x91 => Key::Escape,       // Back (Exit), Samsung's Return
                0x44 | 0x46 | 0x61 => Key::Space, // Play, Pause, Play/Pause
                _ => return Effect::Nothing,
            }),
            // Menu Request: Menu Status "activated".
            (0x8d, _) => Effect::Reply(self.frame(from, &[0x8e, 0])),
            // Give Device Power Status: Report Power Status "on".
            (0x8f, _) => Effect::Reply(self.frame(from, &[0x90, 0])),
            // Set Stream Path names a device. Routing Information and the new
            // address in Routing Change name the input a switch now shows.
            // Like libCEC, only our own address selects us: a switch input
            // above us may show another device.
            (0x86 | 0x81, &[hi, lo, ..]) | (0x80, &[_, _, hi, lo, ..]) => {
                self.active = u16::from_be_bytes([hi, lo]) == self.pa;
                if self.active {
                    Effect::Selected(self.active_source())
                } else {
                    Effect::Nothing
                }
            }
            // Request Active Source.
            (0x85, _) if self.active => Effect::Reply(self.active_source()),
            // Active Source: another device took the TV.
            (0x82, &[hi, lo, ..]) => {
                self.active &= u16::from_be_bytes([hi, lo]) == self.pa;
                Effect::Nothing
            }
            // Feature Abort and User Control Released need no answer. Standby
            // is ignored: most laptops cannot be woken over CEC again.
            (0x00 | 0x45 | 0x36, _) => Effect::Nothing,
            // Anything else for us alone: Feature Abort "unrecognized opcode".
            _ if to == self.la && from != BROADCAST => Effect::Reply(self.frame(from, &[0, op, 0])),
            _ => Effect::Nothing,
        }
    }

    fn active_source(&self) -> Vec<u8> {
        let [hi, lo] = self.pa.to_be_bytes();
        self.frame(BROADCAST, &[0x82, hi, lo])
    }

    fn frame(&self, to: u8, body: &[u8]) -> Vec<u8> {
        [&[(self.la << 4) | to][..], body].concat()
    }
}

/// `struct cec_msg`, 56 bytes.
#[repr(C)]
#[derive(Default)]
struct Msg {
    /// tx_ts and rx_ts.
    timestamps: [u64; 2],
    len: u32,
    timeout: u32,
    /// sequence and flags.
    sequence_flags: [u32; 2],
    msg: [u8; 16],
    /// reply, rx_status, tx_status and the four transmit counters.
    status: [u8; 7],
}

/// `struct cec_log_addrs`, 92 bytes.
#[repr(C)]
#[derive(Default)]
struct LogAddrs {
    log_addr: [u8; 4],
    log_addr_mask: u16,
    cec_version: u8,
    num_log_addrs: u8,
    vendor_id: u32,
    flags: u32,
    osd_name: [u8; 15],
    primary_device_type: [u8; 4],
    log_addr_type: [u8; 4],
    all_device_types: [u8; 4],
    features: [[u8; 12]; 4],
}

const _: () = assert!(size_of::<Msg>() == 56 && size_of::<LogAddrs>() == 92);

/// The kernel's `_IOC` as on x86 and Arm: the direction (1 write, 2 read) in
/// the top two bits, then the argument's size, the type 'a' and the number.
const fn ioc(dir: u32, nr: u32, size: usize) -> u32 {
    dir << 30 | (size as u32) << 16 | (b'a' as u32) << 8 | nr
}
const G_PHYS_ADDR: u32 = ioc(2, 1, size_of::<u16>());
const G_LOG_ADDRS: u32 = ioc(2, 3, size_of::<LogAddrs>());
const S_LOG_ADDRS: u32 = ioc(3, 4, size_of::<LogAddrs>());
const TRANSMIT: u32 = ioc(3, 5, size_of::<Msg>());
const RECEIVE: u32 = ioc(3, 6, size_of::<Msg>());
const S_MODE: u32 = ioc(1, 9, size_of::<u32>());

fn ioctl<T>(file: &File, request: u32, arg: &mut T) -> io::Result<()> {
    // SAFETY: each request is built from the size of the T it points to.
    if unsafe { libc::ioctl(file.as_raw_fd(), request as _, arg as *mut T) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

static STATE: Mutex<String> = Mutex::new(String::new());
const WAITING: &str = "cec.waiting";

/// For About: the adapter in use, or why the TV remote does not work. Empty
/// while the first look is under way.
pub fn state() -> String {
    let state = STATE.lock().unwrap();
    if state.starts_with("cec.") {
        t(&state).into()
    } else {
        state.clone()
    }
}

/// A text of the menu by its ID, an adapter's path or a system error. Writes
/// each new state once to tv-ui's log.
fn set(state: String) {
    let mut current = STATE.lock().unwrap();
    if *current != state {
        eprintln!("cec: {}", state.trim_start_matches("cec."));
        *current = state;
    }
}

fn describe(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(libc::ENOENT | libc::ENODEV | libc::ENXIO) => "cec.missing".into(),
        Some(libc::EACCES | libc::EPERM) => "cec.denied".into(),
        Some(libc::ENONET) => WAITING.into(),
        _ => error.to_string(),
    }
}

/// Listens to the TV on a worker thread and looks again every 5 seconds
/// without an adapter or after an error.
pub fn start(menu: &MenuWindow) {
    let menu = menu.as_weak();
    std::thread::spawn(move || {
        loop {
            let Err(error) = run(&menu);
            set(describe(&error));
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

fn phys(file: &File) -> io::Result<u16> {
    let mut pa = 0;
    ioctl(file, G_PHYS_ADDR, &mut pa).map(|_| pa)
}

/// The first adapter that is not a TV's own: 0.0.0.0 is the TV, such as
/// vivid's HDMI input. Ours may have no address until the TV is on.
// ponytail: the first one only; pick by a valid address if a laptop with
// CEC on two ports waits on the wrong one.
fn open() -> io::Result<(String, File)> {
    let mut error = io::Error::from_raw_os_error(libc::ENOENT);
    for name in crate::about::names("/dev")
        .into_iter()
        .filter(|n| n.starts_with("cec"))
    {
        let path = format!("/dev/{name}");
        // Right after it appears, udev has not yet opened it to the video group.
        let file = File::options().read(true).write(true).open(&path);
        match file.and_then(|file| Ok((phys(&file)?, file))) {
            Ok((0, _)) => {}
            Ok((_, file)) => return Ok((path, file)),
            Err(e) => error = e,
        }
    }
    Err(error)
}

fn run(menu: &slint::Weak<MenuWindow>) -> io::Result<std::convert::Infallible> {
    let (path, file) = open()?;
    // CEC_MODE_INITIATOR | CEC_MODE_FOLLOWER: the kernel still answers the
    // address and name requests and passes us the rest.
    ioctl(&file, S_MODE, &mut 0x11u32)?;
    let mut addrs = LogAddrs::default();
    ioctl(&file, G_LOG_ADDRS, &mut addrs)?;
    // An address claimed before, by us or cec-ctl, stays in use.
    if addrs.num_log_addrs == 0 {
        // One playback device on CEC 1.4. Without ALLOW_RC_PASSTHRU in the
        // flags, the kernel does not also type the buttons as a keyboard.
        addrs = LogAddrs {
            cec_version: 5,
            num_log_addrs: 1,
            vendor_id: u32::MAX,
            ..Default::default()
        };
        addrs.osd_name[..5].copy_from_slice(b"PC TV");
        addrs.primary_device_type[0] = 4;
        addrs.log_addr_type[0] = 3;
        // With an address, blocks while it polls the bus for a free logical
        // one. Without, the kernel claims it once the TV gives an address.
        ioctl(&file, S_LOG_ADDRS, &mut addrs)?;
    }
    let mut bus = Bus {
        la: 0xff,
        pa: 0xffff,
        active: false,
    };
    loop {
        // Returns after a second without a message to read the addresses again.
        let mut msg = Msg {
            timeout: 1000,
            ..Default::default()
        };
        let received = match ioctl(&file, RECEIVE, &mut msg) {
            Err(e) if matches!(e.raw_os_error(), Some(libc::ETIMEDOUT | libc::EINTR)) => false,
            result => result.map(|_| true)?,
        };
        // The TV turning on, another HDMI input or a replug changes both.
        let pa = phys(&file)?;
        ioctl(&file, G_LOG_ADDRS, &mut addrs)?;
        bus.active &= pa == bus.pa;
        (bus.pa, bus.la) = (pa, addrs.log_addr[0]);
        // Without a TV the physical address is f.f.f.f and no logical one is claimed.
        let ready = pa != 0xffff && bus.la != 0xff;
        set(if ready { path.clone() } else { WAITING.into() });
        if !(received && ready) {
            continue;
        }
        match bus.handle(&msg.msg[..(msg.len as usize).min(16)]) {
            Effect::Press(key) => {
                eprintln!("cec: key {key:?}");
                let _ = menu.upgrade_in_event_loop(move |menu| press(&menu, key));
            }
            Effect::Reply(frame) => transmit(&file, &frame)?,
            Effect::Selected(frame) => {
                let _ = menu.upgrade_in_event_loop(|menu| crate::sleep::selected(&menu));
                transmit(&file, &frame)?;
            }
            Effect::Nothing => {}
        }
    }
}

/// Waits until the frame is sent. A TV that does not acknowledge it is no error.
fn transmit(file: &File, frame: &[u8]) -> io::Result<()> {
    let mut msg = Msg {
        len: frame.len() as u32,
        ..Default::default()
    };
    msg.msg[..frame.len()].copy_from_slice(frame);
    ioctl(file, TRANSMIT, &mut msg)
}

/// Like the keyboard, also on the pairing page that the phone may not use:
/// the first key wakes the menu.
fn press(menu: &MenuWindow, key: Key) {
    let ui = menu.global::<Ui>();
    let waking = ui.get_asleep() || ui.get_countdown() > 0;
    ui.invoke_activity();
    // The terminal covers the menu, which must not take keys unseen.
    if ui.get_terminal_open() {
        if key == Key::Home {
            crate::developer::close_terminal();
        }
    } else if !waking {
        let text = SharedString::from(key);
        let window = menu.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }
}

#[test]
fn cec_ioctl_numbers_and_states() {
    // The kernel's values for these ioctls on x86 and Arm.
    assert_eq!(G_PHYS_ADDR, 0x80026101);
    assert_eq!(G_LOG_ADDRS, 0x805c6103);
    assert_eq!(S_LOG_ADDRS, 0xc05c6104);
    assert_eq!(TRANSMIT, 0xc0386105);
    assert_eq!(RECEIVE, 0xc0386106);
    assert_eq!(S_MODE, 0x40046109);
    let state = |errno| describe(&io::Error::from_raw_os_error(errno));
    assert_eq!(state(libc::ENOENT), "cec.missing");
    assert_eq!(state(libc::EACCES), "cec.denied");
    assert_eq!(state(libc::ENONET), WAITING);
    assert!(state(libc::EBUSY).contains("busy"));
}

#[test]
fn cec_buttons_answers_and_input_selection() {
    use Effect::{Nothing, Press, Reply, Selected};
    // Behind a switch on the TV's input 1.0.0.0, next to a device on 1.1.0.0.
    let mut bus = Bus {
        la: 4,
        pa: 0x1200,
        active: false,
    };
    let ours = [0x4f, 0x82, 0x12, 0];
    let steps: &[(&[u8], Effect)] = &[
        // The TV's User Control Pressed, then Released.
        (&[0x04, 0x44, 0x00], Press(Key::Return)),
        (&[0x04, 0x44, 0x2b], Press(Key::Return)),
        (&[0x04, 0x44, 0x01], Press(Key::UpArrow)),
        (&[0x04, 0x44, 0x02], Press(Key::DownArrow)),
        (&[0x04, 0x44, 0x03], Press(Key::LeftArrow)),
        (&[0x04, 0x44, 0x04], Press(Key::RightArrow)),
        (&[0x04, 0x44, 0x09], Press(Key::Home)),
        (&[0x04, 0x44, 0x0d], Press(Key::Escape)),
        (&[0x04, 0x44, 0x91], Press(Key::Escape)),
        (&[0x04, 0x44, 0x44], Press(Key::Space)),
        (&[0x04, 0x44, 0x46], Press(Key::Space)),
        (&[0x04, 0x44, 0x61], Press(Key::Space)),
        (&[0x04, 0x44, 0x41], Nothing), // Volume Up
        (&[0x04, 0x44, 0x42], Nothing), // Volume Down
        (&[0x04, 0x44, 0x43], Nothing), // Mute
        (&[0x04, 0x45], Nothing),
        (&[0x04, 0x8d, 2], Reply(vec![0x40, 0x8e, 0])), // Menu Request
        (&[0x54, 0x8f], Reply(vec![0x45, 0x90, 0])),    // the switch's Give Device Power Status
        (&[0x04, 0x1a, 1], Reply(vec![0x40, 0, 0x1a, 0])), // Give Deck Status
        (&[0x04, 0, 0x1a, 0], Nothing),                 // Feature Abort
        (&[0x04, 0x36], Nothing),                       // Standby for us
        (&[0x0f, 0x36], Nothing),                       // Standby for all
        (&[0x0f, 0x84, 0, 0, 0], Nothing),              // the TV's Report Physical Address
        (&[0xf4, 0x1a, 1], Nothing),                    // from Unregistered
        (&[0x08, 0x44, 1], Nothing),                    // for another playback device
        (&[0x04], Nothing),                             // poll
        (&[], Nothing),
        (&[0x0f, 0x85], Nothing), // Request Active Source while not shown
        (&[0x0f, 0x86, 0x12, 0], Selected(ours.to_vec())), // Set Stream Path to us
        (&[0x0f, 0x85], Reply(ours.to_vec())),
        (&[0x0f, 0x86, 0x11, 0], Nothing), // to the device next to us
        (&[0x0f, 0x85], Nothing),
        (&[0x0f, 0x80, 0, 0, 0x10, 0], Nothing), // Routing Change to the switch's input
        (&[0x5f, 0x81, 0x12, 0], Selected(ours.to_vec())), // the switch's Routing Information
        (&[0x8f, 0x82, 0x11, 0], Nothing),       // Active Source from the device next to us
        (&[0x0f, 0x85], Nothing),
        (&[0x5f, 0x80, 0x11, 0, 0x12, 0], Selected(ours.to_vec())), // the switch's Routing Change
        (&[0x0f, 0x80, 0x10, 0, 0, 0], Nothing),                    // the TV moves to its own tuner
        (&[0x0f, 0x85], Nothing),
    ];
    for (msg, effect) in steps {
        assert_eq!(&bus.handle(msg), effect, "{msg:x?}");
    }
}

#[test]
fn cec_keys_wake_first_and_do_not_pass_the_terminal() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    ui.set_section(0);
    crate::navigation::go(&ui, crate::Page::Settings, 0);
    ui.set_asleep(true);
    press(&menu, Key::DownArrow);
    assert_eq!((ui.get_asleep(), ui.get_focus_id()), (false, 0));
    // The logo video after waking takes no keys.
    ui.set_intro(false);
    ui.set_terminal_open(true);
    press(&menu, Key::DownArrow);
    assert_eq!(ui.get_focus_id(), 0);
    ui.set_terminal_open(false);
    press(&menu, Key::DownArrow);
    assert_ne!(ui.get_focus_id(), 0);
    press(&menu, Key::Home);
    assert_eq!(ui.get_page(), crate::Page::Home);
}
