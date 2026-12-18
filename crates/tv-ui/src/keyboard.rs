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

pub fn show(ui: &Ui, page: usize) {
    let code = i18n::chrome_locale()
        .0
        .split(['-', '_'])
        .next()
        .unwrap_or("en");
    let keys: &[&str] = match ui.get_keyboard() {
        0 => &[CZ, ACCENTS],
        1 => &[US, ACCENTS],
        _ => pages(code),
    };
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
