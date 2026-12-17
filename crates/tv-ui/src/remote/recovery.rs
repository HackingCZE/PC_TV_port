//! A paired tab can recognize this TV without sending credentials to candidate IPs.
use super::{Access, Duration, Instant, Ipv4Addr};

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

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Phone {
    pub name: String,
    pub token: String,
    pub last_seen: std::cell::Cell<i64>,
    recovery: Option<Recovery>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Recovery {
    original: Ipv4Addr,
    #[serde(skip)]
    moved: Option<Instant>,
    id: String,
    ticket: String,
    // Independent 128-bit proofs for each usable host. HTTP pages cannot rely on SubtleCrypto.
    proofs: String,
}

impl Phone {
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

impl Access {
    pub fn bind(&mut self, next: Option<Ipv4Addr>) {
        self.cancel();
        if self.endpoint != next || next.is_none() {
            self.phones.retain_mut(|phone| {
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
        self.endpoint = next;
    }

    pub fn expire_moved(&mut self) -> bool {
        let before = self.phones.len();
        self.phones
            .retain(|p| !p.token.is_empty() || p.moved().is_some());
        self.phones.len() != before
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
        Ok(phone.token.clone())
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
