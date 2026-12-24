//! Same-user local control. No listener on a network port and no shell commands.
use super::{Bookmark, MenuWindow, Rc, RefCell, Ui, screen};
use slint::ComponentHandle;
use std::io::{self, IsTerminal, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::time::Duration;

const HELP: &str = "pctv favorite add NAME URL | favorite remove NAME
pctv app add NAME /absolute/path | app remove NAME
pctv set wallpaper|accent|text-size|sleep|fps NUMBER
pctv screenshot > FILE.png
pctv key up|down|left|right|ok|back|home|delete|CHARACTER ...
pctv restart | logs | updates";

fn address() -> io::Result<SocketAddr> {
    let uid = rustix::process::getuid().as_raw();
    let instance = std::env::var("PC_TV_INSTANCE").unwrap_or_default();
    SocketAddr::from_abstract_name(format!("pc-tv-port.{uid}.control.{instance}").as_bytes())
}

fn secure(stream: &UnixStream) -> io::Result<()> {
    if rustix::net::sockopt::socket_peercred(stream)?.uid != rustix::process::getuid() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))
}

fn request(args: &[String]) -> io::Result<String> {
    let mut socket = UnixStream::connect_addr(&address()?)?;
    secure(&socket)?;
    serde_json::to_writer(&socket, args)?;
    socket.shutdown(std::net::Shutdown::Write)?;
    let mut reply = String::new();
    socket.read_to_string(&mut reply)?;
    Ok(reply)
}

fn fail(error: impl std::fmt::Display) -> ! {
    eprintln!("{error}");
    std::process::exit(1)
}

pub fn cli() -> ! {
    let args: Vec<_> = std::env::args().skip(2).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] | ["help" | "--help"] => println!("{HELP}"),
        ["logs"] => {
            let file = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                .join("tv-ui.log");
            let result = std::process::Command::new("tail")
                .args(["-n", "100"])
                .arg(file)
                .status();
            if !result.is_ok_and(|s| s.success()) {
                std::process::exit(1);
            }
        }
        ["updates"] => match crate::updates::available() {
            Some(Some(latest)) => {
                let installed = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
                let status = if latest > installed {
                    "Update available"
                } else {
                    "Up to date"
                };
                println!("{status} (installed {installed}, latest {latest})");
            }
            Some(None) => println!("No release tags"),
            None => {
                eprintln!("Cannot read release tags");
                std::process::exit(1);
            }
        },
        ["screenshot"] if io::stdout().is_terminal() => {
            fail("A terminal cannot show a PNG. Use pctv screenshot > FILE.png")
        }
        command => {
            let reply = request(&args)
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or("Cannot contact the TV menu".into());
            if reply != "ok" {
                fail(reply);
            }
            // The menu only permits these two. They concern the whole screen,
            // whichever program is in front.
            let done = match command {
                ["screenshot"] => screen::screenshot(),
                ["key", names @ ..] => screen::press(names),
                _ => Ok(()),
            };
            match done {
                Err(error) => fail(error),
                Ok(()) if command == ["screenshot"] => {}
                Ok(()) => println!("ok"),
            }
        }
    }
    std::process::exit(0)
}

fn serve(mut stream: UnixStream, weak: &slint::Weak<MenuWindow>) -> io::Result<()> {
    secure(&stream)?;
    let mut input = String::new();
    (&stream).take(8193).read_to_string(&mut input)?;
    if input.len() > 8192 {
        return stream.write_all(b"Request too long");
    }
    let (tx, rx) = std::sync::mpsc::channel();
    weak.upgrade_in_event_loop(move |window| {
        let result = window.global::<Ui>().invoke_control(input.into());
        let _ = tx.send(result.to_string());
    })
    .map_err(|_| io::ErrorKind::BrokenPipe)?;
    let result = rx
        .recv_timeout(Duration::from_secs(4))
        .map_err(|_| io::ErrorKind::TimedOut)?;
    if result == "restart" {
        stream.write_all(b"ok")?;
        stream.shutdown(std::net::Shutdown::Write)?;
        let _ = slint::quit_event_loop();
        Ok(())
    } else {
        stream.write_all(result.as_bytes())
    }
}

pub fn attach(menu: &MenuWindow, sites: Rc<RefCell<Vec<Bookmark>>>, writable: bool) {
    let weak = menu.as_weak();
    menu.global::<Ui>().on_control(move |input| {
        super::apply(&weak.unwrap(), &mut sites.borrow_mut(), writable, &input)
            .unwrap_or_else(|error| error)
            .into()
    });
}

pub fn listen(menu: &MenuWindow) {
    if !menu.global::<Ui>().get_developer() {
        return;
    }
    let Ok(listener) = address().and_then(|addr| UnixListener::bind_addr(&addr)) else {
        eprintln!("Could not start the pctv control socket");
        return;
    };
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = serve(stream, &weak);
        }
    });
}
