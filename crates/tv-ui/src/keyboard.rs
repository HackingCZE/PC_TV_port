//! The UI has four rows of ten keys. The extra page key cycles through
//! native letters, marks, Latin letters and uppercase for URLs and passwords.
use crate::{Ui, i18n};
use slint::{ModelRc, SharedString};

const US: &str = "1234567890qwertyuiopasdfghjkl.zxcvbnm-/:";
const CZ: &str = "1234567890qwertzuiopasdfghjkl.yxcvbnm-/:";
const ACCENTS: &str = "ěščřžýáíéůúťďňóĚŠČŘŽÝÁÍÉÚŮŤĎŇÓ@_?!#,=+%&";
const UPPER: &str = "1234567890QWERTYUIOPASDFGHJKL.ZXCVBNM-/:";
const PUNCTUATION: &str = r##"!@#$%^&*()_+-={}[]|\:;'"<>,.?/~`12345678"##;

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
    let letters: Vec<SharedString> = keys[page]
        .chars()
        .chain("1234567890-./:@_?!#$%&*()[]{}+~,.=<>|^;".chars())
        .take(40)
        .map(|c| c.to_string().into())
        .collect();
    ui.set_key_page(page as i32);
    ui.set_diacritics(page != 0);
    ui.set_letters(ModelRc::from(letters.as_slice()));
}

pub fn next(ui: &Ui) {
    show(ui, ui.get_key_page() as usize + 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MenuWindow, navigation, password};
    use slint::{ComponentHandle, Model};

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
}
