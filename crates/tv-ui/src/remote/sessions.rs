//! Pairings belong to this login's service. PINs and pending address changes
//! never survive a menu restart.
use super::{Access, Phone};
use std::net::SocketAddrV4;
use tv_core::protocol;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct ListenerId {
    addr: SocketAddrV4,
    windows_http: bool,
    dynamic: bool,
}

impl Access {
    pub fn restore(&mut self) {
        let Ok(bytes) = protocol::phone_sessions() else { return };
        let Ok((id, phones)) = serde_json::from_slice::<(ListenerId, Vec<Phone>)>(&bytes)
        else { return };
        self.endpoint = id.dynamic.then_some(*id.addr.ip());
        self.listener = Some(id);
        self.phones = phones;
        self.language = crate::i18n::current();
    }

    pub(super) fn listen_at(&mut self, addr: SocketAddrV4, windows_http: bool, dynamic: bool) {
        let id = ListenerId { addr, windows_http, dynamic };
        let same = self.listener.as_ref().is_some_and(|old| {
            old.windows_http == windows_http && old.dynamic == dynamic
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
        self.remember();
    }

    pub(super) fn remember(&self) {
        if cfg!(test) || self.listener.is_none() {
            return;
        }
        // A moved phone has no valid cookie. Never extend its five-minute
        // window by serializing an old ticket without its monotonic deadline.
        let active: Vec<_> = self.phones.iter().filter(|p| !p.token.is_empty()).collect();
        let bytes = serde_json::to_vec(&(&self.listener, active)).unwrap_or_default();
        if protocol::save_phone_sessions(&bytes).is_err() {
            eprintln!("Could not update phone sessions in tv-service");
        }
    }
}
