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
    Launch(App),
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
    SocketAddr::from_abstract_name(format!("pc-tv-port.{uid}.v2").as_bytes())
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
    match read_byte(connect(app as u8)?)? {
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
    fn snapshot_round_trip_and_truncation() {
        let memory = Memory::from_kib(8192, 1345).unwrap();
        let mut bytes = vec![];
        send(&mut bytes, memory).unwrap();
        assert_eq!(receive(bytes.as_slice()).unwrap(), memory);
        assert!(receive(&bytes[..15]).is_err());
        assert!(receive(&[0; 16][..]).is_err());
    }
}
