use crate::memory::Memory;
use std::io::{self, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum App {
    Chrome = 1,
    Video = 2,
    Photos = 3,
    Files = 4,
}

impl App {
    pub const ALL: [Self; 4] = [Self::Chrome, Self::Video, Self::Photos, Self::Files];
}

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Memory,
    PhoneSessions,
    SavePhoneSessions(Vec<u8>),
    Launch(App),
    Status,
    Website(Website),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Website(url::Url);

impl Website {
    pub fn parse(address: &str) -> Option<Self> {
        let url = url::Url::parse(address).ok()?;
        (matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.as_str().len() <= 2048)
            .then_some(Self(url))
    }

    pub fn address(&self) -> &str {
        self.0.as_str()
    }

    pub fn host(&self) -> &str {
        self.0.host_str().unwrap_or_default()
    }

    /// The address a link on this page points to, if it is a website too.
    pub fn join(&self, link: &str) -> Option<Self> {
        Self::parse(self.0.join(link).ok()?.as_str())
    }
}

#[derive(Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LaunchResult {
    Started = 0,
    Unavailable = 1,
    Failed = 2,
}

// One request per connection. Linux removes the name on process exit.
fn address() -> io::Result<SocketAddr> {
    let uid = rustix::process::getuid().as_raw();
    let mut name = format!("pc-tv-port.{uid}.v2");
    if let Some(instance) = std::env::var_os("PC_TV_INSTANCE").filter(|s| !s.is_empty()) {
        name.push('.');
        name.push_str(&instance.to_string_lossy());
    }
    SocketAddr::from_abstract_name(name.as_bytes())
}

pub fn listen() -> io::Result<UnixListener> {
    UnixListener::bind_addr(&address()?)
}

fn check_peer(stream: &UnixStream) -> io::Result<()> {
    if rustix::net::sockopt::socket_peercred(stream)?.uid != rustix::process::getuid() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let timeout = Some(Duration::from_millis(500));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)
}

fn read_byte(mut input: impl Read) -> io::Result<u8> {
    let mut byte = [0];
    input.read_exact(&mut byte)?;
    Ok(byte[0])
}

pub fn request(stream: &UnixStream) -> io::Result<Request> {
    check_peer(stream)?;
    match read_byte(stream)? {
        0 => Ok(Request::Memory),
        5 => Ok(Request::Status),
        7 => Ok(Request::PhoneSessions),
        8 => read_sessions(stream).map(Request::SavePhoneSessions),
        6 => {
            let mut size = [0; 2];
            (&*stream).read_exact(&mut size)?;
            let mut buffer = [0; 2048];
            let bytes = buffer
                .get_mut(..u16::from_le_bytes(size) as usize)
                .ok_or(io::ErrorKind::InvalidData)?;
            (&*stream).read_exact(bytes)?;
            std::str::from_utf8(bytes)
                .ok()
                .and_then(Website::parse)
                .map(Request::Website)
                .ok_or_else(|| io::ErrorKind::InvalidData.into())
        }
        code => App::ALL
            .into_iter()
            .find(|app| *app as u8 == code)
            .map(Request::Launch)
            .ok_or_else(|| io::ErrorKind::InvalidData.into()),
    }
}

fn connect(code: u8) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect_addr(&address()?)?;
    check_peer(&stream)?;
    stream.write_all(&[code])?;
    Ok(stream)
}

pub fn launch(app: App) -> io::Result<LaunchResult> {
    result(connect(app as u8)?)
}

pub fn open(site: Website) -> io::Result<LaunchResult> {
    let mut stream = connect(6)?;
    let bytes = site.address().as_bytes();
    stream.write_all(&(bytes.len() as u16).to_le_bytes())?;
    stream.write_all(bytes)?;
    result(stream)
}

pub fn status() -> io::Result<[u8; 4]> {
    let mut bytes = [0; 4];
    connect(5)?.read_exact(&mut bytes)?;
    Ok(bytes)
}

// Only the same-UID menu and service exchange this in-memory snapshot. The
// service does not interpret it or log its contents, even on a short read.
const SESSION_LIMIT: usize = 1024 * 1024;

fn read_sessions(mut stream: &UnixStream) -> io::Result<Vec<u8>> {
    let mut size = [0; 4];
    stream.read_exact(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    if len > SESSION_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; len];
    stream.read_exact(&mut data)?;
    Ok(data)
}

pub fn send_sessions(mut stream: &UnixStream, sessions: &[u8]) -> io::Result<()> {
    if sessions.len() > SESSION_LIMIT {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    stream.write_all(&(sessions.len() as u32).to_le_bytes())?;
    stream.write_all(sessions)
}

pub fn phone_sessions() -> io::Result<Vec<u8>> {
    read_sessions(&connect(7)?)
}

pub fn save_phone_sessions(sessions: &[u8]) -> io::Result<()> {
    let stream = connect(8)?;
    send_sessions(&stream, sessions)?;
    if read_byte(stream)? != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn result(stream: UnixStream) -> io::Result<LaunchResult> {
    match read_byte(stream)? {
        0 => Ok(LaunchResult::Started),
        1 => Ok(LaunchResult::Unavailable),
        2 => Ok(LaunchResult::Failed),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

pub fn send_launch(mut out: impl Write, result: LaunchResult) -> io::Result<()> {
    out.write_all(&[result as u8])
}

pub fn send(mut out: impl Write, memory: Memory) -> io::Result<()> {
    out.write_all(&memory.total_kib().to_le_bytes())?;
    out.write_all(&memory.available_kib().to_le_bytes())
}

pub fn read_memory() -> io::Result<Memory> {
    receive(connect(0)?)
}

fn receive(mut input: impl Read) -> io::Result<Memory> {
    let mut total = [0; 8];
    let mut available = [0; 8];
    input.read_exact(&mut total)?;
    input.read_exact(&mut available)?;
    Memory::from_kib(u64::from_le_bytes(total), u64::from_le_bytes(available))
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bounded_web_addresses_are_allowed() {
        for raw in [
            "file:///tmp",
            "javascript:void(0)",
            "--no-sandbox",
            "http://user:pass@example.org",
        ] {
            assert!(Website::parse(raw).is_none());
        }
        assert!(Website::parse(&format!("https://example.org/{}", "a".repeat(2048))).is_none());
        let (mut client, server) = UnixStream::pair().unwrap();
        let bytes = "https://example.org/";
        client.write_all(&[6, bytes.len() as u8, 0]).unwrap();
        client.write_all(bytes.as_bytes()).unwrap();
        assert_eq!(
            request(&server).unwrap(),
            Request::Website(Website::parse(bytes).unwrap())
        );
        client.write_all(&[6, 255, 255]).unwrap();
        assert!(request(&server).is_err());
    }

    #[test]
    fn only_known_commands_are_accepted() {
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(&[0]).unwrap();
        assert_eq!(request(&server).unwrap(), Request::Memory);
        for app in App::ALL {
            client.write_all(&[app as u8]).unwrap();
            assert_eq!(request(&server).unwrap(), Request::Launch(app));
        }
        client.write_all(&[255]).unwrap();
        assert_eq!(
            request(&server).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn phone_sessions_are_length_delimited_and_bounded() {
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(&[8]).unwrap();
        send_sessions(&client, b"abc").unwrap();
        assert_eq!(request(&server).unwrap(), Request::SavePhoneSessions(b"abc".to_vec()));
        client.write_all(&[7]).unwrap();
        assert_eq!(request(&server).unwrap(), Request::PhoneSessions);
        send_sessions(&server, b"abc").unwrap();
        assert_eq!(read_sessions(&client).unwrap(), b"abc");
        client.write_all(&[8]).unwrap();
        client.write_all(&u32::MAX.to_le_bytes()).unwrap();
        assert_eq!(request(&server).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn snapshot_round_trip_and_truncation() {
        let memory = Memory::from_kib(8192, 1345).unwrap();
        let mut bytes = vec![];
        send(&mut bytes, memory).unwrap();
        assert_eq!(receive(bytes.as_slice()).unwrap(), memory);
        assert!(receive(&bytes[..15]).is_err());
        assert!(receive(&[0; 16][..]).is_err());
    }
}
