//! The pages Wi-Fi, Cable, Bluetooth and Speed test in Settings.
use super::*;
use crate::connectivity::{activate, first, navigate};
use std::collections::BTreeSet;

const PAGES: [Section; 4] = [
    Section::Network,
    Section::Cable,
    Section::Bluetooth,
    Section::Speed,
];

/// The real menu without a window, whose pages ask no radio.
fn menu() -> MenuWindow {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    menu.global::<Net>().on_refresh(|| {});
    menu.global::<Net>().on_sample(|_| {});
    menu
}

fn item(name: &str, detail: &str, security: &str, connected: bool) -> RadioItem {
    RadioItem {
        name: name.into(),
        detail: detail.into(),
        security: security.into(),
        connected,
        ..Default::default()
    }
}

/// What an adapter answered: whether it can be switched, and names.
fn found(net: &Net, switch: bool, names: &[&str]) {
    let items: Vec<_> = names.iter().map(|name| item(name, "", "", false)).collect();
    net.set_devices(ModelRc::from(items.as_slice()));
    net.set_available(switch);
    net.set_adapter("Adapter".into());
    net.set_address("192.0.2.7".into());
}

#[test]
fn network_arrows_reach_every_control() {
    let menu = menu();
    let net = menu.global::<Net>();
    for (section, switch, names, last) in [
        (Section::Network, true, &["A", "B", "C"][..], 14),
        (Section::Network, true, &[], 11),
        // Under WSL and without an adapter there is no switch (11).
        (Section::Network, false, &["A"], 12),
        (Section::Network, false, &[], 10),
        (Section::Bluetooth, true, &["A", "B"], 13),
        (Section::Cable, false, &["eth0"], 12),
        (Section::Cable, false, &[], 10),
        (Section::Speed, false, &[], 10),
    ] {
        navigation::settings(&menu, section);
        found(&net, switch, names);
        let start = first(&menu);
        assert_eq!(menu.global::<Ui>().get_focus_id(), start);
        let mut reached = BTreeSet::from([start]);
        let mut left = vec![start];
        while let Some(id) = left.pop() {
            for (dx, dy) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                let next = navigate(&menu, id, dx, dy);
                if reached.insert(next) {
                    left.push(next);
                }
            }
            // Up alone and Left alone come to where nothing further is.
            for (dx, dy) in [(0, -1), (-1, 0)] {
                let mut at = id;
                let ends = (0..10).any(|_| {
                    let next = navigate(&menu, at, dx, dy);
                    std::mem::replace(&mut at, next) == next
                });
                assert!(ends, "{section:?} from {id}");
            }
        }
        let expected: BTreeSet<i32> = (10..=last).filter(|&id| switch || id != 11).collect();
        assert_eq!(reached, expected, "{section:?} with {names:?}");
    }
}

#[test]
fn network_pages_never_show_devices_of_another() {
    let menu = menu();
    let net = menu.global::<Net>();
    // Something of Bluetooth is there when Wi-Fi is opened first.
    navigation::settings(&menu, Section::Bluetooth);
    found(&net, true, &["Headphones"]);
    for (section, tab) in [
        (Section::Network, 0),
        (Section::Cable, 2),
        (Section::Bluetooth, 1),
    ] {
        navigation::settings(&menu, section);
        assert_eq!(net.get_tab(), tab, "{section:?}");
        assert_eq!(net.get_devices().row_count(), 0, "{section:?}");
        assert_eq!(
            (net.get_adapter(), net.get_address()),
            ("".into(), "—".into())
        );
        assert!(!net.get_available());
        found(&net, true, &["Mine"]);
        // The speed test leaves what was found.
        navigation::settings(&menu, Section::Speed);
        navigation::settings(&menu, section);
        assert_eq!(net.get_devices().row_count(), 1);
    }
}

#[test]
fn network_devices_open_a_page_and_back_returns() {
    let menu = menu();
    let ui = menu.global::<Ui>();
    for section in [Section::Network, Section::Cable, Section::Bluetooth] {
        navigation::settings(&menu, section);
        found(&menu.global::<Net>(), false, &["A", "B"]);
        activate(&menu, 13);
        assert_eq!(ui.get_page(), Page::Connection);
        assert_eq!(menu.global::<Net>().get_selected_device().name, "B");
        press(&menu, Key::Escape);
        assert_eq!(
            (ui.get_page(), ui.get_section(), ui.get_focus_id()),
            (Page::Settings, section, first(&menu))
        );
    }
}

/// A page asks for what it shows once it opens, and no other page does.
#[test]
fn network_pages_ask_only_for_what_they_show() {
    let menu = menu();
    let net = menu.global::<Net>();
    let asked = Rc::new(Cell::new([0, 0]));
    let count = asked.clone();
    net.on_refresh(move || count.set([count.get()[0] + 1, count.get()[1]]));
    let count = asked.clone();
    net.on_sample(move |_| count.set([count.get()[0], count.get()[1] + 1]));
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    let opened = |section| {
        asked.set([0, 0]);
        navigation::settings(&menu, section);
        // Input over the page creates what is on it.
        let position = LogicalPosition::new(20., 20.);
        menu.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        asked.get()
    };
    assert_eq!(PAGES.map(opened), [[1, 0], [1, 0], [1, 0], [0, 1]]);
    assert_eq!(opened(Section::Power), [0, 0]);
    menu.hide().unwrap();
}

#[test]
fn network_preview_shows_samples() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    let net = menu.global::<Net>();
    for (section, rows) in PAGES.into_iter().zip([3, 1, 2, 2]) {
        navigation::settings(&menu, section);
        assert_eq!(net.get_devices().row_count(), rows, "{section:?}");
        assert!(net.get_devices().row_data(0).unwrap().connected);
    }
    assert_eq!(net.get_values().row_data(0).unwrap(), "1.2 Mbps");
}

#[test]
#[ignore = "Render the four connection pages with sample data"]
fn render_connection_pages() {
    let menu = dashboard(false).unwrap();
    let net = menu.global::<Net>();
    net.on_refresh(|| {});
    net.on_sample(|_| {});
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_millis(450), move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        let net = menu.global::<Net>();
        ui.set_text_size(2);
        let language = |code: &str| {
            let names = ui.get_languages();
            let index = names.iter().position(|name| name.starts_with(code));
            crate::i18n::select(&menu, index.unwrap() as i32);
        };
        let show = |section, name: &str, id| {
            navigation::settings(&menu, section);
            let tab = net.get_tab() as usize;
            let open = format!("23 %  ·  {}", t("net.open"));
            let devices = match tab {
                0 => vec![
                    item("Domácí síť 5G", "87 %  ·  WPA2", "WPA2", true),
                    item("Sousedé", "54 %  ·  WPA2 WPA3", "WPA2", false),
                    item("Cafe free", &open, "", false),
                ],
                1 => vec![
                    item("WH-1000XM4", t("connected"), "", true),
                    item("Xbox Wireless Controller", t("paired"), "", false),
                    item("JBL Flip 5", t("net.nearby"), "", false),
                ],
                _ => vec![item("enp2s0", t("connected"), "", true)],
            };
            net.set_devices(ModelRc::from(devices.as_slice()));
            net.set_adapter(["Wi-Fi", "Bluetooth", "Ethernet"][tab].into());
            net.set_available(tab != 2);
            net.set_powered(true);
            net.set_detail(t("connected").into());
            net.set_address("192.168.1.42".into());
            let values = ["1.2 Mbps", "84 kbps", "—", "enp2s0  ·  192.168.1.42"];
            net.set_values(ModelRc::from(&values.map(slint::SharedString::from)[..]));
            ui.set_focus_id(id);
            snapshot(&menu, name);
        };
        language("CS");
        show(Section::Network, "connection-wifi", 12);
        show(Section::Cable, "connection-cable", 10);
        show(Section::Bluetooth, "connection-bluetooth", 11);
        show(Section::Speed, "connection-speed", 10);
        // During a test and after it.
        net.set_testing(true);
        snapshot(&menu, "connection-speed-testing");
        net.set_testing(false);
        let results = ["93.4 Mbps", "880 kbps", "12 ms"];
        net.set_results(ModelRc::from(&results.map(slint::SharedString::from)[..]));
        snapshot(&menu, "connection-speed-results");
        // More than fit, while it looks again.
        show(Section::Network, "connection-wifi", 12);
        let mut many = vec![item("Network", "40 %  ·  WPA2", "WPA2", false); 12];
        // The longest name a network can have.
        let long = "Network with a name of 32 signs.";
        many[5] = item(long, "100 %  ·  WPA1 WPA2", "WPA2", true);
        net.set_devices(ModelRc::from(many.as_slice()));
        net.set_busy(true);
        ui.set_focus_id(18);
        snapshot(&menu, "connection-wifi-many");
        net.set_busy(false);
        // Without an adapter, under WSL and before the first answer.
        let nothing = |adapter: &str, detail: &str, name: &str| {
            net.set_available(false);
            net.set_devices(ModelRc::default());
            net.set_adapter(adapter.into());
            net.set_detail(detail.into());
            net.set_address("—".into());
            net.set_busy(adapter.is_empty());
            ui.set_focus_id(10);
            snapshot(&menu, name);
            net.set_busy(false);
        };
        nothing(t("net.no_wifi"), t("net.nm"), "connection-wifi-none");
        let intel = "Intel(R) Wi-Fi 6E AX211 160MHz";
        nothing(intel, t("net.access"), "connection-wifi-host");
        nothing("", "", "connection-wifi-wait");
        navigation::settings(&menu, Section::Cable);
        nothing(t("net.no_lan"), t("net.nm"), "connection-cable-none");
        for (code, name) in [("RU", "connection-wifi-ru"), ("AR", "connection-wifi-ar")] {
            language(code);
            show(Section::Network, name, 12);
        }
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
}
