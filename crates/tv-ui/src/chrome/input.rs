use super::{Event, Result, Size};
use slint::platform::Key;
use std::collections::HashMap;
use x11rb::connection::Connection;
use x11rb::protocol::{xproto::*, xtest::ConnectionExt as _};
use x11rb::rust_connection::RustConnection;
use xkeysym::{Keysym, key};

pub(super) struct Input<'a> {
    c: &'a RustConnection,
    keys: HashMap<u32, (u8, bool)>,
}
impl<'a> Input<'a> {
    pub fn new(c: &'a RustConnection) -> Result<Self> {
        let start = c.setup().min_keycode;
        let map = c
            .get_keyboard_mapping(start, c.setup().max_keycode - start + 1)?
            .reply()?;
        let mut keys = HashMap::new();
        let mut free = Vec::new();
        for (i, pair) in map
            .keysyms
            .chunks(map.keysyms_per_keycode as usize)
            .enumerate()
        {
            let code = start + i as u8;
            if pair.iter().all(|n| *n == 0) {
                free.push(code);
            }
            for (shift, symbol) in pair.iter().take(2).enumerate() {
                if *symbol != 0 {
                    keys.entry(*symbol).or_insert((code, shift == 1));
                }
            }
        }
        // Slint delivers composed text. Add Czech pairs to unused keys on the private display.
        for ch in "áčďéěíňóřšťúůýž".chars() {
            let Some(code) = free.pop() else { break };
            let lower = Keysym::from_char(ch).raw();
            let upper = Keysym::from_char(ch.to_uppercase().next().unwrap()).raw();
            c.change_keyboard_mapping(1, code, 2, &[lower, upper])?
                .check()?;
            keys.insert(lower, (code, false));
            keys.insert(upper, (code, true));
        }
        Ok(Self { c, keys })
    }

    fn inject(&self, kind: u8, detail: u8) -> Result<()> {
        self.c.xtest_fake_input(kind, detail, 0, 0, 0, 0, 0)?;
        Ok(())
    }

    fn key(&self, symbol: u32, ctrl: bool, shift: bool, alt: bool) -> Result<()> {
        let Some(&(code, upper)) = self.keys.get(&symbol) else {
            return Ok(());
        };
        let modifiers = [
            (ctrl, key::Control_L),
            (shift || upper, key::Shift_L),
            (alt, key::Alt_L),
        ];
        for (held, key) in modifiers {
            if held {
                self.inject(KEY_PRESS_EVENT, self.keys[&key].0)?;
            }
        }
        self.inject(KEY_PRESS_EVENT, code)?;
        self.inject(KEY_RELEASE_EVENT, code)?;
        for (held, key) in modifiers.into_iter().rev() {
            if held {
                self.inject(KEY_RELEASE_EVENT, self.keys[&key].0)?;
            }
        }
        Ok(())
    }

    pub fn send(&mut self, event: Event, size: Size) -> Result<()> {
        match event {
            Event::Pointer(x, y, button, scroll) => {
                let coord = |v: f32, max: u16| (v * max as f32).clamp(0., (max - 1) as f32) as i16;
                self.c.xtest_fake_input(
                    MOTION_NOTIFY_EVENT,
                    0,
                    0,
                    self.c.setup().roots[0].root,
                    coord(x, size.width),
                    coord(y, size.height),
                    0,
                )?;
                if scroll != 0. {
                    let wheel = if scroll < 0. { 4 } else { 5 };
                    self.inject(BUTTON_PRESS_EVENT, wheel)?;
                    self.inject(BUTTON_RELEASE_EVENT, wheel)?;
                } else if button != 0 {
                    self.inject(
                        if button > 0 {
                            BUTTON_PRESS_EVENT
                        } else {
                            BUTTON_RELEASE_EVENT
                        },
                        button.unsigned_abs() as u8,
                    )?;
                }
            }
            Event::Key(text, ctrl, shift, alt) => {
                for ch in text.chars() {
                    let special = [
                        (Key::Return, key::Return),
                        (Key::Escape, key::Escape),
                        (Key::Tab, key::Tab),
                        (Key::Backspace, key::BackSpace),
                        (Key::Delete, key::Delete),
                        (Key::LeftArrow, key::Left),
                        (Key::RightArrow, key::Right),
                        (Key::UpArrow, key::Up),
                        (Key::DownArrow, key::Down),
                        (Key::PageUp, key::Page_Up),
                        (Key::PageDown, key::Page_Down),
                        (Key::End, key::End),
                        (Key::F5, key::F5),
                        (Key::F6, key::F6),
                        (Key::F11, key::F11),
                    ]
                    .into_iter()
                    .find(|(k, _)| ch == char::from(*k));
                    if let Some((_, sym)) = special {
                        self.key(sym, ctrl, shift, alt)?;
                    } else if !ch.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&ch) {
                        self.key(
                            Keysym::from_char(ch).raw(),
                            ctrl,
                            shift && (ctrl || alt),
                            alt,
                        )?;
                    }
                }
            }
            Event::Paste
            | Event::Pause
            | Event::Resume(_)
            | Event::Quit
            | Event::Kill
            | Event::Direct(_)
            | Event::Resize(_)
            | Event::Stop
            | Event::Answer(..) => {}
        }
        self.c.flush()?;
        Ok(())
    }
}
