mod linux;

use std::io;
use tv_core::protocol;

fn main() -> io::Result<()> {
    let listener = protocol::listen()?;
    eprintln!("tv-service ready");
    for connection in listener.incoming() {
        let stream = connection?;
        if let Err(error) = linux::memory().and_then(|sample| protocol::send(stream, sample)) {
            eprintln!("Cannot report memory: {error}");
        }
    }
    Ok(())
}
