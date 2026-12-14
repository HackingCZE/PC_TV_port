use crate::memory::Memory;
use std::io::{self, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::time::Duration;

// One read-only snapshot per connection. Linux removes the name on process exit.
fn address() -> io::Result<SocketAddr> {
    SocketAddr::from_abstract_name(b"pc-tv-port.memory.v1")
}

pub fn listen() -> io::Result<UnixListener> {
    UnixListener::bind_addr(&address()?)
}

pub fn send(mut out: impl Write, memory: Memory) -> io::Result<()> {
    out.write_all(&memory.total_kib().to_le_bytes())?;
    out.write_all(&memory.available_kib().to_le_bytes())
}

pub fn read_memory() -> io::Result<Memory> {
    let stream = UnixStream::connect_addr(&address()?)?;
    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
    receive(stream)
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
    fn snapshot_round_trip_and_truncation() {
        let memory = Memory::from_kib(8192, 1345).unwrap();
        let mut bytes = vec![];
        send(&mut bytes, memory).unwrap();
        assert_eq!(receive(bytes.as_slice()).unwrap(), memory);
        assert!(receive(&bytes[..15]).is_err());
        assert!(receive(&[0; 16][..]).is_err());
    }
}
