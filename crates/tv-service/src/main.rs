mod apps;
mod linux;

use std::io::{self, Write};
use std::os::unix::net::UnixStream;
use tv_core::protocol::{self, Request};

fn handle(mut stream: UnixStream) -> io::Result<()> {
    match protocol::request(&stream)? {
        Request::Memory => protocol::send(stream, linux::memory()?),
        Request::Status => stream.write_all(&apps::status()),
        Request::Website(site) => protocol::send_launch(stream, apps::open(site)),
        Request::Launch(app) => protocol::send_launch(stream, apps::launch(app)),
    }
}

fn main() -> io::Result<()> {
    let listener = protocol::listen()?;
    eprintln!("tv-service ready");
    for connection in listener.incoming() {
        if let Err(error) = handle(connection?) {
            eprintln!("Request failed: {error}");
        }
    }
    Ok(())
}
