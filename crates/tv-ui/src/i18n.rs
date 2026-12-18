use crate::{MenuWindow, Ui};
use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, SharedString};
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[derive(Deserialize)]
struct Language {
    code: String,
    name: String,
    locale: String,
    strings: BTreeMap<String, String>,
}

const CS: &str = include_str!("../locales/cs.json");
const EN: &str = include_str!("../locales/en.json");

fn load(dir: &Path) -> Vec<Language> {
    let mut list: Vec<Language> = [CS, EN].map(|s| serde_json::from_str(s).unwrap()).into();
    for file in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(lang) = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Language>(&bytes).ok())
        else {
            eprintln!("Invalid translation file {}", path.display());
            continue;
        };
        if path.file_stem().and_then(|s| s.to_str()) != Some(&lang.code)
            || lang.name.trim().is_empty()
            || [&lang.code, &lang.locale].iter().any(|s| {
                s.is_empty()
                    || !s
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            })
        {
            continue;
        }
        if let Some(base) = list.iter_mut().find(|l| l.code == lang.code) {
            base.strings.extend(lang.strings);
        } else {
            list.push(lang);
        }
    }
    list[2..].sort_by(|a, b| a.code.cmp(&b.code));
    list
}

static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(|| {
    let dir = std::env::var_os("PC_TV_LOCALES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("locales"));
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

fn apply(ui: &Ui, index: usize) {
    use_language(index);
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
    // The language chosen in PC TV, otherwise the one chosen in the installer.
    let saved = crate::config_dir()
        .filter(|_| !ui.get_demo())
        .and_then(|dir| fs::read_to_string(dir.join("language")).ok());
    let index = match saved {
        Some(code) => LANGUAGES.iter().position(|l| l.code == code.trim()),
        None if !ui.get_demo() => Some(system(std::env::var("LANG").ok().as_deref())),
        None => None,
    };
    apply(ui, index.unwrap_or_default());
}

/// The language of the system's LANG, which the installer sets: cs_CZ.UTF-8
/// is Czech. One PC TV doesn't have is English.
fn system(lang: Option<&str>) -> usize {
    let code = lang.unwrap_or_default().split(['_', '.', '@']).next();
    let find = |code: &str| LANGUAGES.iter().position(|l| l.code == code);
    code.and_then(find)
        .or_else(|| find("en"))
        .unwrap_or_default()
}

pub fn select(window: &MenuWindow, index: i32) {
    let ui = window.global::<Ui>();
    let index = index as usize;
    let Some(language) = LANGUAGES.get(index) else {
        return;
    };
    apply(&ui, index);
    window.set_message("".into());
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
    fn system_language_or_english() {
        let code = |lang| LANGUAGES[system(lang)].code.as_str();
        assert_eq!(code(Some("cs_CZ.UTF-8")), "cs");
        assert_eq!(code(Some("en_GB.UTF-8")), "en");
        assert_eq!(code(Some("de_DE.UTF-8")), "en");
        assert_eq!(code(Some("C.UTF-8")), "en");
        assert_eq!(code(None), "en");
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
        assert_eq!(languages[2].strings["yes"], "Áno");
        assert_eq!(languages[0].code, "cs");
    }
}
