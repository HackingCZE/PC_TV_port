mod apps;
mod linux;
mod splash;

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
    // Only the TV session sets this, see image/session.sh.
    if std::env::var_os("PC_TV_FULLSCREEN").is_some() {
        std::thread::spawn(|| {
            if let Err(error) = splash::show() {
                eprintln!("No start screen: {error}");
            }
        });
    }
    let listener = protocol::listen()?;
    eprintln!("tv-service ready");
    for connection in listener.incoming() {
        if let Err(error) = handle(connection?) {
            eprintln!("Request failed: {error}");
        }
    }
    Ok(())
}
