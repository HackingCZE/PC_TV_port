//! Which listener the stored phones belong to. PINs and pending address
//! changes never survive a restart.
use super::Access;
use std::net::SocketAddrV4;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct ListenerId {
    addr: SocketAddrV4,
    windows_http: bool,
    dynamic: bool,
}

impl Access {
    /// Takes the listener in use. Phones paired at another kind of listener,
    /// or at another fixed address, are forgotten.
    pub(super) fn listen_at(&mut self, addr: SocketAddrV4, windows_http: bool, dynamic: bool) {
        let id = ListenerId {
            addr,
            windows_http,
            dynamic,
        };
        let same = self.listener.as_ref().is_none_or(|old| {
            old.windows_http == windows_http
                && old.dynamic == dynamic
                && old.addr.port() == addr.port()
                && (dynamic || old.addr.ip() == addr.ip())
        });
        if !same {
            self.phones.clear();
        }
        self.listener = Some(id);
        self.windows_http = windows_http;
        // A fixed address has no handoff tickets. Reopening its exact listener
        // after a restart still permits the original session cookies.
        if dynamic {
            self.bind(Some(*addr.ip()));
        } else {
            self.cancel();
            self.endpoint = None;
        }
        self.save();
    }
}
