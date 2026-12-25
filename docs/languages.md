# Translating PC TV

Choose a language during setup or open **Settings → Look and language → Language
and keyboard**. With more than twelve languages the list scrolls, also with a mouse wheel.
The TV remembers the language code across restarts.

## Add a personal translation

Create a UTF-8 file named `sk.json`, for example.

```json
{
  "code": "sk",
  "name": "Slovenčina",
  "locale": "sk_SK",
  "strings": {
    "settings": "Nastavenia",
    "language": "Jazyk",
    "photo.count": "Fotografia {number} z {count}"
  }
}
```

The `code` must match the filename without `.json`. Use the language's own
name and a locale such as `sk_SK`. Use only ASCII letters, digits, hyphens
and underscores for the code and locale. Include at least one translation.
Missing IDs in a new language fall back to English. So do blank texts and
texts whose placeholders, such as `{number}`, differ from the English ones.

1. Copy the file to a USB drive and open the drive in **Files** on the TV.
2. Select the JSON file marked **Import language** and press **OK**.
3. Restart PC TV and choose the new language in Settings.

The TV accepts regular files up to 1 MiB. Importing the same code again
replaces that personal translation. The USB importer protects bundled languages.
To remove a personal translation, select another language and delete its file.
If the selected language has no file left, the menu uses English.

You can also put a file directly in `~/.config/pc-tv-port/locales/`
(or `$XDG_CONFIG_HOME/pc-tv-port/locales/`). Files placed here by hand
can override individual strings in a bundled language.
Developers can point `PC_TV_LOCALES_DIR` at a second directory to load
last. Restart the menu to read changes.

## Contribute a bundled language

1. Copy [en.json](../crates/tv-ui/locales/en.json) to a new file beside
   it, change the metadata, and translate every value under `strings`.
   The build picks up new JSON files automatically.
2. Keep the IDs and placeholders such as `{name}` and `{count}`.
   You may reorder placeholders to suit your language. Preserve spaces
   around text joined to numbers, plus any intentional line breaks.
3. From the repository root, run `python3 scripts/check-locales.py`.
   This checks bundled files for invalid metadata, missing or extra IDs,
   duplicate keys, blank text and placeholder mismatches. GitHub does not
   run it for a pull request.
4. Review the menu at the largest text setting. Check setup, Settings,
   Files, the phone remote and a password field. Try short and long names.

## Direction, keyboards and fonts

Arabic and Urdu use a right-to-left menu with mirrored navigation.
The keys of the on-screen keyboard keep their left-to-right order.
For additional right-to-left scripts, see `rtl` in
[i18n.rs](../crates/tv-ui/src/i18n.rs).

Selecting a language also selects its on-screen keyboard. Use **More keys**
to cycle through the available pages. Passwords and website addresses open
on the page with Latin letters. The Chinese layout provides Latin
letters, Pinyin with tone marks and a selection of common Chinese characters.
It does not convert arbitrary Pinyin phrases into Chinese. Choose Czech
QWERTZ or English QWERTY in Settings to override the automatic layout.
Add new layouts in [keyboard.rs](../crates/tv-ui/src/keyboard.rs).
Each page holds four rows of ten Unicode characters.

The installer image carries `fonts-noto-core` for Arabic, Devanagari and
Bengali, and `fonts-noto-cjk` for Chinese, so installing them needs no
network. An update adds them to a TV that lacks them.
For Debian or Ubuntu development, install them with
`sudo apt install fonts-noto-core fonts-noto-cjk` and restart the menu.
