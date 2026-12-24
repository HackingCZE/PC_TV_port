//! The check that runs by itself at start and after waking, and the notice
//! that asks over the menu. It only offers: installing and restarting both wait
//! for an answer.
/// How much of the notes fits the notice.
const ITEMS: usize = 6;
const LENGTH: usize = 120;

/// The first list of the notes says what is new. Its items are cut to their
/// first sentence and lose their Markdown.
fn changes(notes: &str) -> String {
    let mut items = Vec::new();
    for line in notes.lines() {
        if let Some(item) = line.strip_prefix("- ") {
            items.push(format!("•  {}", plain(item)));
        } else if !items.is_empty() && !line.trim().is_empty() && !line.starts_with(' ') {
            break;
        }
    }
    items.truncate(ITEMS);
    items.join("\n")
}

fn plain(item: &str) -> String {
    let mut text = item.replace("**", "").replace('`', "");
    // [text](address) leaves the text.
    while let Some(middle) = text.find("](") {
        let start = text[..middle].rfind('[');
        let (Some(start), Some(end)) = (start, text[middle..].find(')')) else {
            break;
        };
        text.replace_range(middle..=middle + end, "");
        text.remove(start);
    }
    if let Some(end) = text.find(". ") {
        text.truncate(end + 1);
    }
    if text.chars().count() > LENGTH {
        text = text
            .chars()
            .take(LENGTH)
            .collect::<String>()
            .trim_end()
            .to_owned()
            + "…";
    }
    text
}

#[test]
fn notes_become_a_short_list_of_changes() {
    let notes = "Intro. More.\r\n\r\n**New since 0.2.3**\r\n- **Settings → Sound** chooses the [output](https://a.b/c). It can do more.\r\n  Continued.\r\n- Run `pctv`.\r\n\r\n**Update**\r\n- From 0.2.2: Settings.";
    assert_eq!(
        changes(notes),
        "•  Settings → Sound chooses the output.\n•  Run pctv."
    );
    assert_eq!(changes("Only a sentence."), "");
    assert_eq!(changes(&"- a\n".repeat(20)).lines().count(), ITEMS);
    let long = plain(&"ž".repeat(500));
    assert_eq!(long.chars().count(), LENGTH + 1);
    for odd in ["](", "[a](b", "a](b)"] {
        assert_eq!(plain(odd), odd);
    }
}
