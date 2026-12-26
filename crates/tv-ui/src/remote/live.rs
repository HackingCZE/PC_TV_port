//! Apply bounded, relative edits without reading TV field contents back to a phone.
use super::{MenuWindow, Page, Reply, Ui, input};
use crate::{Low, Net, Web, WebArea};
use slint::{ComponentHandle, platform::Key};
use std::{cell::RefCell, io::Read, sync::mpsc, time::Duration};

#[derive(serde::Deserialize)]
struct Edit {
    before: i32,
    erase: usize,
    insert: String,
    after: i32,
    revision: u32,
    #[serde(default)]
    take: Option<u32>,
}

#[derive(Default)]
struct Writer {
    field: (i32, u32),
    revision: u32,
    owner: String,
}

thread_local! {
    static WRITER: RefCell<Writer> = RefCell::default();
}

pub(super) fn release(token: &str) {
    WRITER.with_borrow_mut(|writer| {
        if writer.owner == token {
            writer.owner.clear();
        }
    });
}

pub(super) fn receive(menu: &slint::Weak<MenuWindow>, owner: String, reader: impl Read) -> Reply {
    let mut bytes = Vec::new();
    let bad = Reply { code: 400, ..Default::default() };
    if reader.take(513).read_to_end(&mut bytes).is_err() || bytes.len() > 512 {
        return bad;
    }
    let Ok(edit) = serde_json::from_slice::<Edit>(&bytes) else { return bad };
    if edit.erase > 2048 || edit.before.unsigned_abs() > 2048 || edit.after.unsigned_abs() > 2048
        || edit.insert.chars().any(|c| c.is_control() || ('\u{e000}'..='\u{f8ff}').contains(&c))
    {
        return bad;
    }
    let (send, receive) = mpsc::sync_channel(1);
    let _ = menu.upgrade_in_event_loop(move |menu| {
        let _ = send.send(apply(&menu, owner, edit));
    });
    receive.recv_timeout(Duration::from_secs(2)).unwrap_or(Reply {
        code: 503,
        ..Default::default()
    })
}

fn apply(menu: &MenuWindow, owner: String, edit: Edit) -> Reply {
    let ui = menu.global::<Ui>();
    if super::turned_away(&ui) {
        return Reply { code: 412, ..Default::default() };
    }
    let sleeping = ui.get_asleep() || ui.get_countdown() > 0;
    ui.invoke_activity();
    let web = menu.global::<Web>();
    let chrome = ui.get_page() == Page::Browser && web.get_ready()
        && web.get_area() == WebArea::Page && web.get_pending() == 0;
    let net = menu.global::<Net>();
    let local = ui.get_page() == Page::Favorite
        || (ui.get_page() == Page::Connection && net.get_editable() && !net.get_choosing())
        || (matches!(ui.get_page(), Page::Setup | Page::Settings) && crate::entry::is_open());
    let covered = ui.get_terminal_open() || menu.global::<Low>().get_left() > 0;
    if sleeping || covered || !(chrome || local) {
        return Reply { code: 412, ..Default::default() };
    }

    let field = (ui.get_editor_id(), if chrome { crate::chrome::field_id() } else { 0 });
    let answer = WRITER.with_borrow_mut(|writer| {
        let same = writer.field == field && !writer.owner.is_empty();
        let mut code = 200;
        if same && writer.owner != owner && edit.take != Some(writer.revision) {
            code = 409;
        } else if edit.take.is_some() && (!same || edit.take != Some(writer.revision))
            || edit.revision != 0 && edit.revision != writer.revision && edit.take.is_none()
            || !same && edit.revision != 0 && (edit.before != 0 || edit.erase != 0)
        {
            code = 412;
        } else if !same || writer.owner != owner {
            writer.field = field;
            writer.owner = owner;
            writer.revision = writer.revision.wrapping_add(1).max(1);
        }
        Reply { code, body: writer.revision.to_string(), ..Default::default() }
    });
    if answer.code != 200 {
        return answer;
    }

    let move_by = |delta: i32| {
        if chrome {
            let key = if delta < 0 { Key::LeftArrow } else { Key::RightArrow };
            for _ in 0..delta.unsigned_abs() {
                web.invoke_key(key.into(), false, false, false);
            }
        } else {
            let len = match ui.get_page() {
                Page::Favorite if ui.get_field() == 0 => ui.get_address().chars().count(),
                Page::Favorite => ui.get_name().chars().count(),
                Page::Connection => net.get_passphrase().chars().count(),
                _ => crate::entry::length(&ui),
            };
            ui.set_caret_tail((ui.get_caret_tail() - delta).clamp(0, len as i32));
        }
    };
    move_by(edit.before);
    for _ in 0..edit.erase {
        input(menu, "/key/delete", "");
    }
    input(menu, "/text", &edit.insert);
    move_by(edit.after);
    answer
}

#[test]
fn a_second_phone_needs_the_current_field_revision() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_page(Page::Favorite);
    let edit = |owner: &str, take| apply(&menu, owner.to_owned(), Edit {
        before: 0, erase: 0, insert: String::new(), after: 0, revision: 0, take,
    });
    let first = edit("a", None);
    assert_eq!(first.code, 200);
    let revision = first.body.parse::<u32>().unwrap();
    assert_eq!(edit("b", None).code, 409);
    assert_eq!(edit("b", Some(revision)).code, 200);
    assert_eq!(edit("a", Some(revision)).code, 409);
    ui.set_editor_id(ui.get_editor_id() + 1);
    assert_eq!(edit("a", None).code, 200);
    // The warning about low memory covers the field.
    menu.global::<Low>().set_left(20);
    assert_eq!(edit("a", None).code, 412);
}

#[test]
fn no_phone_types_before_someone_has_signed_in() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_page(Page::Favorite);
    ui.set_locked(true);
    let edit = Edit {
        before: 0, erase: 0, insert: "a".into(), after: 0, revision: 0, take: None,
    };
    assert_eq!(apply(&menu, "a".into(), edit).code, 412);
    assert_eq!(ui.get_address(), "");
}
