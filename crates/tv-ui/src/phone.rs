use crate::{MenuWindow, Page, Section, Ui, navigation, remote::Remote, t};
use slint::{
    ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer, winit_030::WinitWindowAccessor,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

fn qr(url: &str) -> Image {
    // Keep the four-module quiet zone inside the image. The card adds no extra padding.
    let code = qrcode::QrCode::with_error_correction_level(url, qrcode::EcLevel::H)
        .expect("bounded LAN address");
    let size = (code.width() + 8) as u32;
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(size, size);
    for (i, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = i % size as usize;
        let y = i / size as usize;
        let inner = 4..code.width() + 4;
        let dark =
            inner.contains(&x) && inner.contains(&y) && code[(x - 4, y - 4)] == qrcode::Color::Dark;
        *pixel = if dark {
            Rgb8Pixel::new(0, 0, 0)
        } else {
            Rgb8Pixel::new(255, 255, 255)
        };
    }
    Image::from_rgb8(buffer)
}

fn refresh(ui: &Ui, remote: &Remote) {
    let mut state = remote.access.lock().unwrap();
    if let Some(pin) = state.renew_expired() {
        ui.set_phone_pin(pin.into());
    }
    ui.set_validity(state.remaining());
    ui.set_pin_locked(state.locked());
    ui.set_reset_delay(state.cooldown());
    if ui.get_validity() == 0 {
        ui.set_phone_pin("".into());
    }
}

#[derive(Default)]
struct Listener {
    access: std::sync::Arc<std::sync::Mutex<crate::remote::Access>>,
    current: Option<Remote>,
    pending: Option<std::thread::JoinHandle<Option<Remote>>>,
    retry: Option<Instant>,
}

impl Listener {
    fn poll(&mut self, menu: &MenuWindow) {
        let ui = menu.global::<Ui>();
        if self.pending.as_ref().is_some_and(|task| task.is_finished()) {
            self.current = self.pending.take().unwrap().join().ok().flatten();
            if self.current.is_none() {
                self.retry = Some(Instant::now() + Duration::from_secs(3));
            }
        }
        if self.current.as_mut().is_some_and(|r| !r.online()) {
            self.current = None;
            ui.set_phone_url("".into());
            ui.set_qr(Image::default());
            ui.set_phone_pin("".into());
            ui.set_validity(0);
            ui.set_reset_delay(0);
            ui.set_pin_locked(false);
            self.access.lock().unwrap().cancel();
            if ui.get_page() == Page::Pairing {
                ui.set_focus_id(0);
            }
        }
        let paired = {
            use slint::Model;
            let mut state = self.access.lock().unwrap();
            let expired = state.expire_moved();
            ui.set_phones_here(state.connected() as i32);
            let count = ui.get_phones().row_count();
            let visible = ui.get_page() == Page::Settings && ui.get_section() == Section::Phones;
            if visible || expired || state.count() != count {
                let names = state.names();
                ui.set_phones(ModelRc::from(names.as_slice()));
                let statuses = state.presence(ui.get_format() == 1);
                ui.set_phone_status(ModelRc::from(statuses.as_slice()));
                if ui.get_page() == Page::Settings
                    && ui.get_section() == Section::Phones
                    && ui.get_focus_id() > 10 + names.len() as i32
                {
                    ui.set_focus_id(10);
                }
            }
            state.count() > 0
        };
        if ui.get_page() != Page::Pairing && !paired {
            return;
        }
        let Some(remote) = &self.current else {
            if self.pending.is_none() && self.retry.is_none_or(|t| t <= Instant::now()) {
                self.retry = None;
                self.pending = Some(Remote::start(menu, self.access.clone()));
            }
            return;
        };
        if ui.get_page() != Page::Pairing {
            return;
        }
        // Publish the code only after both the listener and any Windows relay are ready.
        if ui.get_phone_url().is_empty() {
            let Some(pin) = remote.access.lock().unwrap().issue() else {
                return;
            };
            let url = remote.url();
            ui.set_phone_pin(pin.into());
            ui.set_local_http(url.starts_with("http://"));
            ui.set_long_url(url.len() > 31);
            ui.set_qr(qr(&url));
            // Beside the address and not in the QR code: older Android phones
            // do not find such a name.
            ui.set_phone_name(remote.named_url().unwrap_or_default().into());
            ui.set_phone_url(url.into());
        }
        refresh(&ui, remote);
    }
}

thread_local! {
    static POINTER: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Only the pointer moved last is on the screen. The phone has just moved its
/// own, so the mouse cursor goes.
pub fn pointer_used(menu: &MenuWindow) {
    POINTER.set(Some(Instant::now()));
    menu.window()
        .with_winit_window(|window| window.set_cursor_visible(false));
}

/// The mouse moved: its cursor comes back and the phone's pointer goes. Chrome's
/// window changing under a mouse at rest reports a move as well, so nothing
/// counts right after the phone.
pub fn mouse_moved(menu: &MenuWindow) {
    if POINTER
        .get()
        .is_some_and(|at| at.elapsed() < Duration::from_millis(500))
    {
        return;
    }
    menu.global::<Ui>().set_cursor_visible(false);
    menu.window()
        .with_winit_window(|window| window.set_cursor_visible(true));
}

pub fn attach(menu: &MenuWindow, popups: crate::chrome::PopupPolicy) {
    let ui = menu.global::<Ui>();
    if ui.get_demo() {
        let url = "http://192.168.1.42/";
        ui.set_phone_url(url.into());
        ui.set_phone_name("http://pctv.local/".into());
        ui.set_qr(qr(url));
    }
    let cursor = slint::Timer::default();
    let weak = menu.as_weak();
    ui.on_cursor_activity(move || {
        let window = weak.unwrap();
        window.global::<Ui>().set_cursor_visible(true);
        let weak = window.as_weak();
        cursor.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_secs(3),
            move || {
                if let Some(window) = weak.upgrade() {
                    window.global::<Ui>().set_cursor_visible(false);
                }
            },
        );
    });
    let mut access = crate::remote::Access::new(popups);
    // Phones paired before, which keep the remote's page available.
    if !ui.get_demo()
        && !cfg!(test)
        && let Some(dir) = crate::config_dir()
    {
        access.restore(&dir);
        ui.set_phones(ModelRc::from(access.names().as_slice()));
        ui.set_phone_status(ModelRc::from(access.presence(ui.get_format() == 1).as_slice()));
    }
    let service = Rc::new(RefCell::new(Listener {
        access: std::sync::Arc::new(std::sync::Mutex::new(access)),
        ..Listener::default()
    }));
    let state = service.clone();
    let weak = menu.as_weak();
    ui.on_phone_tick(move || {
        state.borrow_mut().poll(&weak.unwrap());
    });
    if !ui.get_demo() && slint::Model::row_count(&ui.get_phones()) > 0 {
        ui.invoke_phone_tick();
    }
    let state = service.clone();
    let weak = menu.as_weak();
    ui.on_cancel_pin(move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        if ui.get_demo() {
            return;
        }
        state.borrow().access.lock().unwrap().cancel();
        ui.set_phone_pin("".into());
        ui.set_validity(0);
        ui.set_phone_url("".into());
        ui.set_qr(Image::default());
    });
    let weak = menu.as_weak();
    ui.on_manage_phone(move |action| {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        if action == 0 {
            navigation::go(&ui, Page::Pairing, 0);
            ui.invoke_phone_tick();
            return;
        }
        let current = service.borrow();
        if action > 0 {
            let mut state = current.access.lock().unwrap();
            state.remove((action - 1) as usize);
            let names = state.names();
            ui.set_phones(ModelRc::from(names.as_slice()));
            let statuses = state.presence(ui.get_format() == 1);
            ui.set_phone_status(ModelRc::from(statuses.as_slice()));
            // The tick that counts them stops with the last one.
            ui.set_phones_here(state.connected() as i32);
            ui.set_focus_id((10 + action).min(10 + names.len() as i32));
            return;
        }
        let Some(remote) = &current.current else {
            return;
        };
        let mut state = remote.access.lock().unwrap();
        if action == RESET && state.cooldown() > 0 {
            menu.set_message(t("pair.wait").into());
            return;
        }
        let Some(pin) = state.issue() else {
            menu.set_message(t("pair.error").into());
            return;
        };
        drop(state);
        ui.set_phone_pin(pin.into());
        refresh(&ui, remote);
    });
}

const RESET: i32 = -1;

pub fn action(ui: &Ui, id: i32) {
    match id {
        0 => {
            ui.set_section(Section::Phones);
            navigation::go(ui, Page::Settings, 10);
        }
        1 => ui.invoke_manage_phone(RESET),
        _ => {}
    }
}

#[test]
fn phone_rebinds_and_replaces_the_qr_when_the_interface_changes() {
    use std::net::Ipv4Addr;
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_page(Page::Pairing);
    let mut service = Listener::default();
    // Simulate the former address. Test discovery now returns 127.0.0.1.
    let old = Remote::listen(
        menu.as_weak(),
        false,
        service.access.clone(),
        (Ipv4Addr::new(127, 0, 0, 2), Ipv4Addr::new(255, 0, 0, 0)),
    )
    .unwrap();
    service.current = Some(old);
    service.poll(&menu);
    let first = ui.get_phone_url();
    assert!(first.starts_with("http://127.0.0.2:"));
    let pixels = |image: Image| image.to_rgba8_premultiplied().unwrap().as_slice().to_vec();
    let old_code = pixels(ui.get_qr());
    let deadline = Instant::now() + Duration::from_secs(6);
    while ui.get_phone_url() == first || ui.get_phone_url().is_empty() {
        assert!(Instant::now() < deadline, "listener did not recover");
        std::thread::sleep(Duration::from_millis(25));
        service.poll(&menu);
        if ui.get_phone_url().is_empty() {
            assert_eq!(ui.get_qr().size().width, 0);
            assert!(ui.get_phone_pin().is_empty());
        }
    }
    let url = ui.get_phone_url();
    assert!(url.starts_with("http://127.0.0.1:"));
    assert_eq!(url.as_str(), service.current.as_ref().unwrap().url());
    assert_ne!(pixels(ui.get_qr()), old_code);
    assert_eq!(pixels(ui.get_qr()), pixels(qr(&url)));
    assert_eq!(ui.get_phone_pin().len(), 4);
}

#[test]
fn the_mouse_takes_over_from_the_phones_pointer() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.invoke_cursor_activity();
    pointer_used(&menu);
    mouse_moved(&menu);
    assert!(ui.get_cursor_visible());
    POINTER.set(Instant::now().checked_sub(Duration::from_secs(1)));
    mouse_moved(&menu);
    assert!(!ui.get_cursor_visible());
}
