use crate::{MenuWindow, Ui};
use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, SharedString};
use std::{cell::Cell, collections::BTreeMap, fs, path::Path, sync::LazyLock};

#[derive(Deserialize)]
struct Language {
    code: String,
    name: String,
    locale: String,
    strings: BTreeMap<String, String>,
}

const CS: &str = include_str!("../locales/cs.json");
const EN: &str = include_str!("../locales/en.json");

const SHIPPED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

fn right_to_left(code: &str) -> bool {
    matches!(code.split(['-', '_']).next(), Some("ar" | "ur" | "he" | "fa"))
}

/// The first letter decides a line's direction. One that starts with a Latin
/// name or a placeholder gets an invisible mark, so it still reads from the right.
fn mark_direction(text: &mut String) {
    let rtl = |c: char| ('\u{590}'..='\u{8ff}').contains(&c);
    let first = text.chars().find(|c| c.is_alphabetic());
    if first.is_some_and(|c| !rtl(c)) && text.chars().any(rtl) {
        text.insert(0, '\u{200f}');
    }
}

fn parse(code: &str, data: &[u8]) -> Option<Language> {
    let mut lang: Language = serde_json::from_slice(data).ok()?;
    if code != lang.code
        || lang.name.trim().is_empty()
        || lang.strings.is_empty()
        || [&lang.code, &lang.locale].iter().any(|s| {
            s.is_empty()
                || !s
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
    {
        return None;
    }
    if right_to_left(&lang.code) {
        lang.strings.values_mut().for_each(mark_direction);
    }
    Some(lang)
}

fn read(path: &Path) -> Option<(Language, Vec<u8>)> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    // A user-selected file may be on removable media. Don't follow links or read devices.
    let file = fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(1_048_577).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 1_048_576 {
        return None;
    }
    Some((parse(path.file_stem()?.to_str()?, &bytes)?, bytes))
}

/// Files imports new languages. A USB file cannot silently replace a bundled catalog.
pub fn import(path: &Path) -> Option<()> {
    use std::io::Write;
    let (lang, bytes) = read(path)?;
    if matches!(lang.code.as_str(), "en" | "cs")
        || SHIPPED.iter().any(|(code, _)| *code == lang.code)
    {
        return None;
    }
    let dir = crate::config_dir()?.join("locales");
    fs::create_dir_all(&dir).ok()?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir).ok()?;
    temp.write_all(&bytes).ok()?;
    temp.persist(dir.join(format!("{}.json", lang.code))).ok()?;
    Some(())
}

fn extend(list: &mut Vec<Language>, dir: &Path) {
    for file in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some((lang, _)) = read(&path) else {
            eprintln!("Invalid translation file {}", path.display());
            continue;
        };
        if let Some(base) = list.iter_mut().find(|l| l.code == lang.code) {
            base.strings.extend(lang.strings);
        } else {
            list.push(lang);
        }
    }
}

fn load(dir: &Path) -> Vec<Language> {
    let mut list: Vec<Language> = [CS, EN].map(|s| serde_json::from_str(s).unwrap()).into();
    for &(code, bytes) in SHIPPED {
        list.push(parse(code, bytes).expect("invalid bundled language"));
    }
    extend(&mut list, dir);
    if let Some(extra) = std::env::var_os("PC_TV_LOCALES_DIR") {
        extend(&mut list, Path::new(&extra));
    }
    list[2..].sort_by(|a, b| a.code.cmp(&b.code));
    list
}

static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(|| {
    let dir = crate::config_dir()
        .map(|d| d.join("locales"))
        .unwrap_or_default();
    load(&dir)
});

thread_local! { static CURRENT: Cell<usize> = const { Cell::new(0) }; }

pub fn current() -> usize {
    CURRENT.get()
}
pub fn use_language(index: usize) {
    CURRENT.set(index);
}

pub fn chrome_locale() -> (&'static str, &'static str) {
    let lang = &LANGUAGES[current()];
    (&lang.code, &lang.locale)
}

fn lookup(index: usize, id: &str) -> &'static str {
    LANGUAGES
        .get(index)
        .and_then(|l| l.strings.get(id))
        .or_else(|| LANGUAGES[1].strings.get(id))
        .map_or("?", String::as_str)
}

pub fn t(id: &str) -> &'static str {
    lookup(current(), id)
}

pub fn rtl() -> bool {
    right_to_left(chrome_locale().0)
}

fn apply(ui: &Ui, index: usize) {
    use_language(index);
    ui.set_rtl(rtl());
    ui.set_language(index as i32);
    if ui.get_demo() {
        ui.set_date(t("demo.date").into());
        ui.set_details(t("demo.memory").into());
    } else {
        crate::clock(ui);
    }
}

pub fn attach(ui: &Ui) {
    ui.on_lookup(|id, index| lookup(index as usize, &id).into());
    let names: Vec<SharedString> = LANGUAGES
        .iter()
        .map(|l| format!("{}    {}", l.code.to_ascii_uppercase(), l.name).into())
        .collect();
    ui.set_languages(ModelRc::from(names.as_slice()));
    let index = crate::config_dir()
        .filter(|_| !ui.get_demo())
        .and_then(|dir| fs::read_to_string(dir.join("language")).ok())
        .and_then(|code| LANGUAGES.iter().position(|l| l.code == code.trim()))
        .unwrap_or_default();
    if index < 2 && ui.get_keyboard() == 2 {
        ui.set_keyboard(index as i32);
    }
    apply(ui, index);
}

pub fn select(window: &MenuWindow, index: i32) {
    let ui = window.global::<Ui>();
    let index = index as usize;
    let Some(language) = LANGUAGES.get(index) else {
        return;
    };
    let changed = index != current();
    apply(&ui, index);
    if changed {
        ui.set_keyboard(index.min(2) as i32);
        crate::preferences::changed(window);
    } else {
        window.set_message("".into());
    }
    if !ui.get_demo()
        && crate::config_dir().is_none_or(|dir| {
            fs::create_dir_all(&dir)
                .and_then(|_| fs::write(dir.join("language"), &language.code))
                .is_err()
        })
    {
        window.set_message(t("language.error").into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalogs_match() {
        let cs: Language = serde_json::from_str(CS).unwrap();
        let en: Language = serde_json::from_str(EN).unwrap();
        assert_eq!(
            cs.strings.keys().collect::<Vec<_>>(),
            en.strings.keys().collect::<Vec<_>>()
        );
        for (id, value) in cs.strings {
            assert!(
                !value.trim().is_empty() && !en.strings[&id].trim().is_empty(),
                "{id}"
            );
            let tokens = |s: &str| {
                s.split('{')
                    .skip(1)
                    .map(|p| p.split('}').next().unwrap().to_string())
                    .collect::<std::collections::BTreeSet<_>>()
            };
            assert_eq!(tokens(&value), tokens(&en.strings[&id]), "{id}");
        }
    }

    #[test]
    fn discovers_an_additional_file_without_changing_builtins() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("sk.json"),
            r#"{"code":"sk","name":"Slovenčina","locale":"sk_SK","strings":{"yes":"Áno"}}"#,
        )
        .unwrap();
        let languages = load(dir.path());
        assert_eq!(
            languages.iter().find(|l| l.code == "sk").unwrap().strings["yes"],
            "Áno"
        );
        assert_eq!(languages[0].code, "cs");
    }

    #[test]
    fn right_to_left_lines_keep_their_direction() {
        let strings = r#"{"a":"USB ڈرائیو","b":"{count} منٹ","c":"زبان","d":"Google Chrome"}"#;
        let file = |code| {
            format!(r#"{{"code":"{code}","name":"x","locale":"x","strings":{strings}}}"#)
        };
        let ur = parse("ur", file("ur").as_bytes()).unwrap().strings;
        assert_eq!(ur["a"], "\u{200f}USB ڈرائیو");
        assert_eq!(ur["b"], "\u{200f}{count} منٹ");
        assert_eq!((ur["c"].as_str(), ur["d"].as_str()), ("زبان", "Google Chrome"));
        let en = parse("en", file("en").as_bytes()).unwrap().strings;
        assert_eq!(en["a"], "USB ڈرائیو");
    }
}
