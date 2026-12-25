use super::{Access, header, taps};
use crate::{MenuWindow, Page, Ui};
use slint::{
    ComponentHandle, LogicalPosition,
    platform::{PointerEventButton, WindowEvent},
};
use std::{
    net::{SocketAddr, SocketAddrV4},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use tiny_http::{Header, Method, Request, Response};
use tungstenite::{
    Message, WebSocket,
    handshake::derive_accept_key,
    protocol::{Role, WebSocketConfig},
};

#[derive(Debug, PartialEq)]
pub(super) enum Event {
    Move(i16, i16),
    Scroll(i16),
    Click,
}

impl Event {
    // Five bytes: kind, signed horizontal and vertical deltas in network order.
    // A click has the moment it was made instead, see `taps`.
    fn packet(bytes: &[u8]) -> Option<Self> {
        let &[kind, a, b, c, d] = bytes else {
            return None;
        };
        let x = i16::from_be_bytes([a, b]);
        let y = i16::from_be_bytes([c, d]);
        match kind {
            0 => Some(Self::Move(x, y)),
            1 => Some(Self::Scroll(y)),
            2 => Some(Self::Click),
            _ => None,
        }
    }

    pub(super) fn query(action: &str) -> Option<Self> {
        let (action, query) = action.split_once('?').unwrap_or((action, ""));
        let delta = |name| {
            query
                .split('&')
                .filter_map(|s| s.split_once('='))
                .find(|(k, _)| *k == name)?
                .1
                .parse::<i16>()
                .ok()
        };
        match action {
            "move" => Some(Self::Move(delta("x")?, delta("y")?)),
            "scroll" => Some(Self::Scroll(delta("y")?)),
            "click" => Some(Self::Click),
            _ => None,
        }
    }

    pub(super) fn dispatch(self, menu: &MenuWindow) {
        let ui = menu.global::<Ui>();
        // As in `input`, which the stream does not pass.
        if ui.get_terminal_open() || ui.get_locked() {
            return;
        }
        if ui.get_app_front() {
            return match self {
                Self::Move(x, y) => crate::apps::pointer(Some((x, y))),
                Self::Click => crate::apps::pointer(None),
                Self::Scroll(y) => crate::apps::scroll(y),
            };
        }
        let window = menu.window();
        let size = window.size().to_logical(window.scale_factor());
        if size.width < 1. || size.height < 1. {
            return;
        }
        let mut position = LogicalPosition::new(
            ui.get_cursor_x() * size.width,
            ui.get_cursor_y() * size.height,
        );
        ui.invoke_cursor_activity();
        match self {
            Self::Move(x, y) => {
                position.x = (position.x + f32::from(x)).clamp(0., size.width - 1.);
                position.y = (position.y + f32::from(y)).clamp(0., size.height - 1.);
                ui.set_cursor_x(position.x / size.width);
                ui.set_cursor_y(position.y / size.height);
                window.dispatch_event(WindowEvent::PointerMoved { position });
            }
            Self::Click => {
                let button = PointerEventButton::Left;
                window.dispatch_event(WindowEvent::PointerPressed { position, button });
                window.dispatch_event(WindowEvent::PointerReleased { position, button });
            }
            Self::Scroll(y) => window.dispatch_event(WindowEvent::PointerScrolled {
                position,
                delta_x: 0.,
                delta_y: -f32::from(y),
            }),
        }
        // Last, as Slint shows the mouse cursor again over a button.
        crate::phone::pointer_used(menu);
    }
}

pub(super) fn upgrade(
    req: Request,
    state: &Arc<Mutex<Access>>,
    menu: &slint::Weak<MenuWindow>,
    addr: SocketAddrV4,
    name: Option<&str>,
    relay: Option<SocketAddr>,
) {
    let host = header(&req, "Host");
    let origin = header(&req, "Origin");
    let cookie = header(&req, "Cookie").to_owned();
    let scheme = if req.secure() { "https" } else { "http" };
    let ip = super::authority(&addr.ip().to_string(), addr.port());
    let valid = {
        let access = state.lock().unwrap();
        let source = if let Some(internal) = relay {
            host == internal.to_string() && origin == format!("http://{ip}")
        } else {
            super::known(host, addr, name) && origin == format!("{scheme}://{host}")
        };
        source && access.authorized(&cookie, addr.port())
    };
    let key = header(&req, "Sec-WebSocket-Key");
    if !valid
        || req.method() != &Method::Get
        || !header(&req, "Upgrade").eq_ignore_ascii_case("websocket")
        || !header(&req, "Connection")
            .split(',')
            .any(|s| s.trim().eq_ignore_ascii_case("upgrade"))
        || header(&req, "Sec-WebSocket-Version") != "13"
        || key.len() != 24
    {
        std::thread::spawn(move || req.respond(Response::empty(403)));
        return;
    }
    let response = Response::empty(101).with_header(
        Header::from_bytes("Sec-WebSocket-Accept", derive_accept_key(key.as_bytes())).unwrap(),
    );
    let weak = Arc::downgrade(state);
    let menu = menu.clone();
    std::thread::spawn(move || {
        let config = WebSocketConfig::default()
            .read_buffer_size(1024)
            .write_buffer_size(0)
            .max_message_size(Some(5))
            .max_frame_size(Some(125));
        let mut ws = WebSocket::from_raw_socket(
            req.upgrade("websocket", response),
            Role::Server,
            Some(config),
        );
        let (ack, done) = mpsc::sync_channel(1);
        while let Ok(message) = ws.read() {
            if message.is_ping() || message.is_pong() {
                continue;
            }
            let Message::Binary(bytes) = message else {
                break;
            };
            // The idle RTT probe takes the same queue as movement, without waking the TV.
            let event = match &bytes[..] {
                [3, 0, 0, 0, 0] => None,
                data => match Event::packet(data) {
                    Some(event) => Some(event),
                    None => break,
                },
            };
            if !weak
                .upgrade()
                .is_some_and(|s| s.lock().unwrap().authorized(&cookie, addr.port()))
            {
                break;
            }
            let act = move |menu: &MenuWindow| {
                let ui = menu.global::<Ui>();
                if let Some(event) = event
                    && !super::turned_away(&ui)
                {
                    let waking = ui.get_asleep() || ui.get_countdown() > 0;
                    ui.invoke_activity();
                    if !waking && ui.get_page() != Page::Pairing {
                        event.dispatch(menu);
                    }
                }
            };
            // Acknowledge only after Slint has processed input, including in latency measurements.
            let handled = if let &[2, a, b, c, d] = &bytes[..] {
                let tap = taps::Tap::new(u32::from_be_bytes([a, b, c, d]));
                taps::carry_out(&menu, tap, act)
            } else {
                let sent = ack.clone();
                menu.upgrade_in_event_loop(move |menu| {
                    act(&menu);
                    let _ = sent.send(());
                })
                .is_ok()
                    && done.recv_timeout(Duration::from_secs(2)).is_ok()
            };
            if !handled || ws.send(Message::binary(&b"1"[..])).is_err() {
                break;
            }
        }
        let _ = ws.close(None);
    });
}

#[test]
fn phone_pointer_decodes_signed_motion_and_scroll() {
    assert_eq!(Event::query("move?x=12&y=-8"), Some(Event::Move(12, -8)));
    assert_eq!(Event::query("scroll?y=-9"), Some(Event::Scroll(-9)));
    assert_eq!(Event::query("move?x=4&y=abc"), None);
    assert_eq!(
        Event::packet(&[0, 0, 12, 255, 248]),
        Some(Event::Move(12, -8))
    );
    assert_eq!(Event::packet(&[1, 0, 0, 255, 247]), Some(Event::Scroll(-9)));
    assert_eq!(Event::packet(&[2, 0, 1, 226, 64]), Some(Event::Click));
    assert_eq!(Event::packet(&[0, 0, 1]), None);
    assert_eq!(Event::packet(&[3, 0, 0, 0, 0]), None);
}
