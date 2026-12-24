//! A paired tab can recognize this TV without sending credentials to candidate IPs.
//! The paired phones are kept on disk, so that they outlive a restart.
use super::{Access, Duration, Instant, Ipv4Addr};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

const GRACE: Duration = Duration::from_secs(300);

fn random_hex<const N: usize>() -> Result<String, u16> {
    use std::fmt::Write;
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| 503u16)?;
    let mut out = String::with_capacity(N * 2);
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
    Ok(out)
}

#[derive(Serialize, Deserialize)]
pub(super) struct Phone {
    pub name: String,
    pub token: String,
    #[serde(default)]
    pub last_seen: std::cell::Cell<i64>,
    recovery: Option<Recovery>,
    // Paired at `pctv.local`, see `follow_name`.
    #[serde(default)]
    named: bool,
}

#[derive(Serialize, Deserialize)]
struct Recovery {
    original: Ipv4Addr,
    // Not stored. A phone still looking for the TV when it restarts is gone,
    // because its token is empty.
    #[serde(skip)]
    moved: Option<Instant>,
    id: String,
    ticket: String,
    // Independent 128-bit proofs for each usable host. HTTP pages cannot rely on SubtleCrypto.
    proofs: String,
}

impl Phone {
    /// Its page has called within the last seconds.
    pub(super) fn here(&self, now: i64) -> bool {
        !self.token.is_empty() && now.saturating_sub(self.last_seen.get()) < 15
    }
    pub fn new(name: String, ip: Option<Ipv4Addr>) -> Result<Self, u16> {
        Ok(Self {
            name,
            token: random_hex::<32>()?,
            last_seen: std::cell::Cell::new(chrono::Local::now().timestamp()),
            recovery: match ip {
                Some(original) => Some(Recovery {
                    original,
                    moved: None,
                    id: random_hex::<16>()?,
                    ticket: random_hex::<32>()?,
                    proofs: random_hex::<{ 254 * 16 }>()?,
                }),
                None => None,
            },
            named: false,
        })
    }

    pub fn credentials(&self) -> Option<String> {
        let r = self.recovery.as_ref()?;
        Some(serde_json::json!({"id": r.id, "ticket": r.ticket, "proofs": r.proofs}).to_string())
    }

    fn moved(&self) -> Option<&Recovery> {
        self.recovery
            .as_ref()
            .filter(|r| r.moved.is_some_and(|t| t.elapsed() < GRACE))
    }
}

/// `phones.json`: the phones, and the address and listener they were paired
/// at. Version 0.2.1 stored no listener.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Stored {
    endpoint: Option<Ipv4Addr>,
    listener: Option<super::sessions::ListenerId>,
    phones: Vec<Phone>,
}

impl Access {
    /// Takes the phones paired before from `dir` and keeps changes there. A
    /// missing or unreadable file means none.
    pub fn restore(&mut self, dir: &Path) {
        let data = fs::read(dir.join("phones.json")).unwrap_or_default();
        let stored: Stored = serde_json::from_slice(&data).unwrap_or_default();
        self.endpoint = stored.endpoint;
        self.listener = stored.listener;
        self.phones = stored.phones;
        self.expire_moved();
        self.store = Some(dir.into());
        // The page speaks the TV's language before a phone is paired again.
        self.language = crate::i18n::current();
    }

    /// The file lets a phone in, so only the user may read it, as a temporary
    /// file is created. It is on the disk before it replaces the old one.
    pub(super) fn save(&self) {
        let Some(dir) = &self.store else { return };
        let write = || -> io::Result<()> {
            fs::create_dir_all(dir)?;
            let file = tempfile::NamedTempFile::new_in(dir)?;
            let data = serde_json::json!({
                "endpoint": self.endpoint, "listener": self.listener, "phones": self.phones,
            });
            serde_json::to_writer(&file, &data)?;
            file.as_file().sync_all()?;
            file.persist(dir.join("phones.json"))?;
            Ok(())
        };
        if let Err(error) = write() {
            eprintln!("PC TV could not save the paired phones: {error}");
        }
    }

    /// The phone uses the TV's name, which leads to its new address by itself.
    /// So the phone needs nothing to find it with, and keeps its cookie.
    pub(super) fn follow_name(&mut self, token: &str) {
        if let Some(phone) = self.phones.iter_mut().find(|p| p.token == token) {
            phone.named = true;
            phone.recovery = None;
        }
    }

    pub fn bind(&mut self, next: Option<Ipv4Addr>) {
        self.cancel();
        let old = self.endpoint;
        if self.endpoint != next || next.is_none() {
            self.phones.retain_mut(|phone| {
                if phone.named {
                    let network = |ip: Ipv4Addr| [ip.octets()[0], ip.octets()[1], ip.octets()[2]];
                    return next.is_some() && old.map(network) == next.map(network);
                }
                let (Some(next), Some(r)) = (next, &mut phone.recovery) else {
                    return false;
                };
                if r.original.octets()[..3] != next.octets()[..3] {
                    return false;
                }
                // Invalidate the cookie and any existing input streams before a handoff.
                phone.token.clear();
                r.moved.get_or_insert_with(Instant::now);
                true
            });
        }
        let moved = self.endpoint != next;
        self.endpoint = next;
        if moved {
            self.save();
        }
    }

    pub fn expire_moved(&mut self) -> bool {
        let before = self.phones.len();
        self.phones
            .retain(|p| !p.token.is_empty() || p.moved().is_some());
        let expired = self.phones.len() != before;
        if expired {
            self.save();
        }
        expired
    }

    pub fn proof(&self, id: &str, origin: &str) -> Option<&str> {
        let host = usize::from(self.endpoint?.octets()[3]);
        let r = self
            .phones
            .iter()
            .filter_map(Phone::moved)
            .find(|r| r.id == id && origin == format!("http://{}", r.original))?;
        let offset = host.checked_sub(1)? * 32;
        r.proofs.get(offset..offset + 32)
    }

    pub fn resume(&mut self, ticket: &str) -> Result<String, u16> {
        let phone = self
            .phones
            .iter_mut()
            .find(|p| {
                p.moved().is_some_and(|r| {
                    ticket.len() == r.ticket.len()
                        && openssl::memcmp::eq(ticket.as_bytes(), r.ticket.as_bytes())
                })
            })
            .ok_or(403u16)?;
        *phone = Phone::new(phone.name.clone(), self.endpoint)?;
        let token = phone.token.clone();
        self.save();
        Ok(token)
    }
}

#[test]
fn phone_handoff_is_bound_to_the_new_address_and_single_use() {
    let mut a = Access::default();
    let ip = |last| Some(Ipv4Addr::new(192, 168, 1, last));
    a.bind(ip(101));
    let pin = a.issue().unwrap();
    let token = a.pair(&pin, "phone".into()).unwrap();
    let cookie = format!("pctv_80={token}");
    let info: serde_json::Value =
        serde_json::from_str(&a.paired(&cookie, 80).unwrap().credentials().unwrap()).unwrap();
    let id = info["id"].as_str().unwrap();
    let ticket = info["ticket"].as_str().unwrap();
    let origin = "http://192.168.1.101";
    a.bind(ip(101));
    assert!(a.authorized(&cookie, 80));
    assert!(a.resume(ticket).is_err());
    a.bind(ip(111));
    assert!(!a.authorized(&cookie, 80));
    assert!(!a.authorized("pctv_80=", 80));
    assert!(a.proof(id, "http://192.168.1.103").is_none());
    assert!(a.proof("unknown", origin).is_none());
    assert_eq!(
        a.proof(id, origin),
        Some(&info["proofs"].as_str().unwrap()[110 * 32..111 * 32])
    );
    assert!(a.resume("bad").is_err());
    let new = a.resume(ticket).unwrap();
    assert!(a.authorized(&format!("pctv_80={new}"), 80));
    assert!(a.resume(ticket).is_err());
    assert!(a.proof(id, origin).is_none());
    assert_eq!(a.count(), 1);
    a.bind(Some(Ipv4Addr::new(192, 168, 2, 111)));
    assert_eq!(a.count(), 0);
}

#[test]
fn phones_outlive_a_restart_until_they_are_removed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let ip = |last| Some(Ipv4Addr::new(192, 168, 1, last));
    // PC TV starting again at an address, with the phones paired before.
    let listen = |address: Option<Ipv4Addr>, port, dynamic| {
        let mut a = Access::default();
        a.restore(dir.path());
        a.listen_at(std::net::SocketAddrV4::new(address.unwrap(), port), false, dynamic);
        a
    };
    let start = |address| listen(address, 80, true);
    let mut a = start(ip(101));
    let pin = a.issue().unwrap();
    let cookie = format!("pctv_80={}", a.pair(&pin, "phone".into()).unwrap());
    let file = dir.path().join("phones.json");
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let a = start(ip(101));
    assert!(a.authorized(&cookie, 80));
    assert!(!a.authorized("pctv_80=", 80));
    // At another address the cookie ends, and the phone can only resume.
    let ticket = a.phones[0].recovery.as_ref().unwrap().ticket.clone();
    let mut a = start(ip(111));
    assert!(!a.authorized(&cookie, 80));
    let cookie = format!("pctv_80={}", a.resume(&ticket).unwrap());
    let mut a = start(ip(111));
    assert!(a.authorized(&cookie, 80));
    // One that has not resumed before the next restart is gone.
    drop(start(ip(101)));
    assert_eq!(start(ip(101)).count(), 0);
    let pin = a.issue().unwrap();
    a.pair(&pin, "other".into()).unwrap();
    a.remove(1);
    a.remove(0);
    assert_eq!(start(ip(111)).count(), 0);
    fs::write(&file, "{").unwrap();
    assert_eq!(start(ip(111)).count(), 0);
    // A fixed address has no tickets. The phone stays at the same address and
    // port only.
    let fixed = |address, port| listen(address, port, false);
    let mut a = fixed(ip(5), 8443);
    let pin = a.issue().unwrap();
    let cookie = format!("pctv_8443={}", a.pair(&pin, "fixed".into()).unwrap());
    assert!(fixed(ip(5), 8443).authorized(&cookie, 8443));
    assert_eq!(fixed(ip(6), 8443).count(), 0);
}

#[test]
fn phones_of_version_0_2_1_stay_paired() {
    let dir = tempfile::tempdir().unwrap();
    let old = r#"{"endpoint":"192.168.1.7","phones":[{"name":"phone","token":"abc","recovery":null}]}"#;
    fs::write(dir.path().join("phones.json"), old).unwrap();
    let mut a = Access::default();
    a.restore(dir.path());
    a.listen_at("192.168.1.7:80".parse().unwrap(), false, true);
    assert!(a.authorized("pctv_80=abc", 80));
}

#[test]
fn phone_handoff_respects_expiry_and_revocation() {
    let mut a = Access::default();
    a.bind(Some(Ipv4Addr::new(192, 168, 1, 1)));
    for name in ["one", "two"] {
        let pin = a.issue().unwrap();
        a.pair(&pin, name.into()).unwrap();
    }
    a.bind(Some(Ipv4Addr::new(192, 168, 1, 2)));
    let ticket = a.phones[0].moved().unwrap().ticket.clone();
    a.remove(0);
    assert!(a.resume(&ticket).is_err());
    a.phones[0].recovery.as_mut().unwrap().moved = Some(Instant::now() - GRACE);
    assert!(a.expire_moved());
    assert_eq!(a.count(), 0);
}
