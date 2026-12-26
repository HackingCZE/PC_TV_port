use super::{Bookmark, MenuWindow, Page, Ui, apps, preferences};
use crate::sites;
use slint::ComponentHandle;

pub(super) fn apply(
    menu: &MenuWindow,
    sites: &mut Vec<Bookmark>,
    writable: bool,
    input: &str,
) -> Result<&'static str, &'static str> {
    let ui = menu.global::<Ui>();
    if !ui.get_developer() {
        return Err("Unlock Developer settings first");
    }
    if ui.get_locked() {
        return Err("Sign in on the TV first");
    }
    let args: Vec<String> = serde_json::from_str(input).map_err(|_| "Invalid arguments")?;
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["favorite", args @ ..] => {
            if !writable
                || matches!(ui.get_page(), Page::Favorite | Page::Sites | Page::Setup)
                || ui.get_moving() >= 0
            {
                return Err("Favorites unavailable. Finish editing or setup first.");
            }
            sites::command(&ui, sites, args)?;
            sites::fetch_icons(menu, sites);
        }
        ["app", args @ ..] => apps::change(&ui, args)?,
        ["set", setting, value] => {
            match (*setting, value.parse::<i32>().ok()) {
                ("accent", Some(n @ 0..=3)) => ui.set_accent_index(n),
                ("wallpaper", Some(n @ 0..=3)) => ui.set_wallpaper(n),
                ("text-size", Some(n @ 0..=2)) => ui.set_text_size(n),
                ("sleep", Some(n @ 0..=86399)) => crate::sleep::set_delay(&ui, n),
                ("fps", Some(n @ 0..=1)) => crate::show_fps(&ui, n == 1),
                _ => return Err("Invalid setting or value"),
            }
            preferences::changed(menu);
            if !menu.get_message().is_empty() {
                return Err("Cannot save preferences");
            }
        }
        ["restart"] => return Ok("restart"),
        // Done by `pctv` itself, see screen.rs, once the menu permits it.
        ["screenshot"] | ["key", _, ..] => {}
        _ => return Err("Unknown command. Run pctv help for usage."),
    }
    Ok("ok")
}

#[test]
fn commands_are_refused_while_developer_is_locked() {
    i_slint_backend_testing::init_no_event_loop();
    // The preview saves no preferences.
    let menu = crate::dashboard(true).unwrap();
    let ui = menu.global::<Ui>();
    let mut sites = Vec::new();
    let mut call = |args: &[&str]| {
        let input = serde_json::to_string(args).unwrap();
        apply(&menu, &mut sites, true, &input)
    };
    for args in [
        &["favorite", "add", "Library", "https://example.org/"][..],
        &["app", "remove", "Calculator"],
        &["set", "accent", "1"],
        &["restart"],
        &["screenshot"],
        &["key", "ok"],
    ] {
        assert_eq!(call(args), Err("Unlock Developer settings first"));
    }
    assert_eq!(ui.get_accent_index(), 0);
    ui.set_developer(true);
    for args in [
        &["set", "accent", "1"][..],
        &["screenshot"],
        &["key", "ok", "a"],
    ] {
        assert_eq!(call(args), Ok("ok"));
    }
    assert_eq!(ui.get_accent_index(), 1);
    assert!(call(&["key"]).is_err());
    assert!(sites.is_empty());
}
