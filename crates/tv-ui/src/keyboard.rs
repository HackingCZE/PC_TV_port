//! The UI has four rows of ten keys. The extra page key cycles through
//! native letters, marks, Latin letters and uppercase for URLs and passwords.
use crate::{Ui, i18n};
use slint::{ModelRc, SharedString};

const US: &str = "1234567890qwertyuiopasdfghjkl.zxcvbnm-/:";
const CZ: &str = "1234567890qwertzuiopasdfghjkl.yxcvbnm-/:";
const ACCENTS: &str = "ěščřžýáíéůúťďňóĚŠČŘŽÝÁÍÉÚŮŤĎŇÓ@_?!#,=+%&";
const UPPER: &str = "1234567890QWERTYUIOPASDFGHJKL.ZXCVBNM-/:";
pub const PUNCTUATION: &str = r##"!@#$%^&*()_+-={}[]|\:;'"<>,.?/~`12345678"##;

fn pages(language: &str) -> &'static [&'static str] {
    match language {
        "ru" => &[
            "йцукенгшщзхъфывапролджэячсмитьбюё",
            "ЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮЁ",
            US,
            UPPER,
            PUNCTUATION,
        ],
        "ar" => &[
            "ضصثقفغعهخحجدشسيبلاتنمكطئءؤرلىةوزظذأإآ",
            "ًٌٍَُِّْـٰ٠١٢٣٤٥٦٧٨٩؟؛،٪ٱ",
            US,
            UPPER,
            PUNCTUATION,
        ],
        "ur" => &[
            "قوعرتےئیہپاسدفگھجکلزمچطبنشحخضصثذظغٹڈڑ",
            "آںۃؤءژثصچکەیًَُِّْ،۔؟۱۲۳۴۵۶۷۸۹۰",
            US,
            UPPER,
            PUNCTUATION,
        ],
        "hi" => &[
            "कखगघङचछजझञटठडढणतथदधनपफबभमयरलवशषसह",
            "अआइईउऊऋएऐओऔािीुूृेैोौंःँ़्ॉॅ।०१२३४५६७८९",
            "ऍऑॐॠऌॡऽऎऒऴळॄॢॣॅॆॉॊँंः़ऽ्",
            US,
            UPPER,
            PUNCTUATION,
        ],
        "bn" => &[
            "কখগঘঙচছজঝঞটঠডঢণতথদধনপফবভমযরলশষসহড়ঢ়য়ৎ",
            "অআইঈউঊঋএঐওঔািীুূৃেৈোৌংঃঁ়্।০১২৩৪৫৬৭৮৯",
            "ঌৠৡঽৄৢৣৗ৳",
            US,
            UPPER,
            PUNCTUATION,
        ],
        "zh" => &[
            US,
            "āáǎàēéěèīíǐìōóǒòūúǔùüǖǘǚǜ，。？！：、；“”《》",
            "我的你他她它们是有在了和不这那中上小大国文网影视频音乐电台新闻搜索",
            "一二三四五六七八九十年月日今天地人时分秒北京上海广州家儿童动画片直播剧集频道放",
            UPPER,
            PUNCTUATION,
        ],
        "es" => &[
            "1234567890qwertyuiopasdfghjklñzxcvbnm-/:",
            "áéíóúüñÁÉÍÓÚÜÑ¡¿.@_?!#,=+%&",
            US,
            UPPER,
            PUNCTUATION,
        ],
        "fr" => &[
            "1234567890azertyuiopqsdfghjklmwxcvbn-./:",
            "àâäæçéèêëîïôœùûüÿÀÂÄÆÇÉÈÊËÎÏÔŒÙÛÜŸ.@_?!'",
            US,
            UPPER,
            PUNCTUATION,
        ],
        "pt" => &[
            "1234567890qwertyuiopasdfghjklçzxcvbnm-/:",
            "áàâãçéêíóôõúüÁÀÂÃÇÉÊÍÓÔÕÚÜ.@_?!#,=+%&",
            US,
            UPPER,
            PUNCTUATION,
        ],
        _ => &[US, UPPER, PUNCTUATION],
    }
}

fn chosen(ui: &Ui) -> &'static [&'static str] {
    let code = i18n::chrome_locale()
        .0
        .split(['-', '_'])
        .next()
        .unwrap_or("en");
    match ui.get_keyboard() {
        0 => &[CZ, ACCENTS],
        1 => &[US, ACCENTS],
        _ => pages(code),
    }
}

/// Passwords and addresses need Latin letters. A language with another script
/// has them on a later page, the others on their first.
pub fn show_latin(ui: &Ui) {
    let page = chosen(ui).iter().position(|keys| keys.contains('a'));
    show(ui, page.unwrap_or_default());
}

pub fn show(ui: &Ui, page: usize) {
    let keys = chosen(ui);
    let page = page % keys.len();
    ui.set_key_page(page as i32);
    ui.set_diacritics(page != 0);
    let rest = "1234567890-./:@_?!#$%&*()[]{}+~,.=<>|^;";
    fill(ui, keys[page].chars().chain(rest.chars()).take(40));
}

/// Puts four rows of ten on the keys. A right-to-left menu counts the columns
/// from the right, but no keyboard is mirrored, so there each row goes in
/// backwards.
pub fn fill(ui: &Ui, keys: impl Iterator<Item = char>) {
    let mut letters: Vec<SharedString> = keys.map(|c| c.to_string().into()).collect();
    if ui.get_rtl() {
        letters.chunks_mut(10).for_each(|row| row.reverse());
    }
    ui.set_letters(ModelRc::from(letters.as_slice()));
}

pub fn next(ui: &Ui) {
    show(ui, ui.get_key_page() as usize + 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MenuWindow, Net, Page, RadioItem, connectivity, navigation, password};
    use slint::platform::{Key, WindowEvent};
    use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

    fn preview() -> MenuWindow {
        i_slint_backend_testing::init_no_event_loop();
        crate::dashboard(true).unwrap()
    }

    fn choose(menu: &MenuWindow, code: &str) {
        let languages = menu.global::<Ui>().get_languages();
        let row = languages.iter().position(|name| name.starts_with(code));
        i18n::select(menu, row.unwrap() as i32);
    }

    #[test]
    fn passwords_and_addresses_open_on_latin_letters() {
        let menu = preview();
        let ui = menu.global::<Ui>();
        let latin = || ui.get_letters().iter().any(|key| key == "q");
        for code in ["RU", "AR", "UR", "HI", "BN", "ZH", "ES", "FR", "PT"] {
            choose(&menu, code);
            password::open(&ui);
            assert!(latin(), "password in {code}");
            password::close(&ui);
            navigation::new_favorite(&ui, "", "", 0);
            assert!(latin(), "address in {code}");
            // The name is written in the language's own letters, and back on
            // the address the Latin ones return.
            ui.invoke_activate(52);
            assert_eq!((ui.get_field(), ui.get_key_page()), (1, 0), "{code}");
            ui.invoke_activate(0);
            assert!(latin(), "address again in {code}");
        }
    }

    #[test]
    fn keys_are_not_mirrored_in_a_right_to_left_menu() {
        let menu = preview();
        let (ui, net) = (menu.global::<Ui>(), menu.global::<Net>());
        net.set_selected_device(RadioItem {
            security: "WPA2".into(),
            ..Default::default()
        });
        menu.window().set_size(LogicalSize::new(1920., 1080.));
        menu.show().unwrap();
        let send = |event| menu.window().dispatch_event(event);
        // OK on the letter that is leftmost in a row, found with the mouse.
        let leftmost = |row: f32| {
            let position = LogicalPosition::new(462., 542. + row * 100.);
            send(WindowEvent::PointerMoved { position });
            ui.invoke_activate(ui.get_focus_id());
        };
        for (code, first) in [("AR", "ض"), ("UR", "ق")] {
            choose(&menu, code);
            net.set_passphrase("".into());
            connectivity::key_set(&ui, 0);
            navigation::go(&ui, Page::Connection, 0);
            leftmost(1.);
            assert_eq!(net.get_passphrase(), "q", "{code}");
            // Right is W. Two to the left of it is More keys, beside Q.
            for key in [Key::RightArrow, Key::Return, Key::LeftArrow, Key::LeftArrow] {
                send(WindowEvent::KeyPressed { text: key.into() });
                send(WindowEvent::KeyReleased { text: key.into() });
            }
            assert_eq!((net.get_passphrase(), ui.get_focus_id()), ("qw".into(), 23));
            // A key of the physical keyboard lights its own key on the screen.
            let q = ui.get_letters().iter().position(|key| key == "q").unwrap();
            send(WindowEvent::KeyPressed { text: "q".into() });
            assert_eq!(ui.get_held().row_data(2 + q + q / 10), Some(true));
            // The symbols, then the language's own letters.
            ui.invoke_activate(34);
            leftmost(0.);
            for _ in 0..3 {
                ui.invoke_activate(23);
            }
            assert_eq!(ui.get_key_page(), 0);
            leftmost(0.);
            assert_eq!(net.get_passphrase(), format!("qwq!{first}"));
            send(WindowEvent::KeyReleased { text: "q".into() });
        }
        menu.hide().unwrap();
    }
}
