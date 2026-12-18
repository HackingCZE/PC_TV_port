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
        _ => return Err("Unknown command. Run pctv help for usage."),
    }
    Ok("ok")
}
