# Extending PC TV

[Language](#add-a-language) · [Settings](#add-a-setting-or-a-page-of-settings) · [Home](#add-a-home-tile-or-app) · [Phone](#add-a-phone-control) · [Service protocol](#extend-the-service-protocol)

Start with the [development setup](development.md). Use `--design` for layout and keyboard navigation. Run `bash scripts/dev.sh` for persistence, Chrome, phone pairing and service requests.

Most changes start in [tv-ui](../crates/tv-ui). Slint draws the screen and forwards input. Rust owns navigation and actions. Put shared rules and wire formats in [tv-core](../crates/tv-core/src) and service handlers in [tv-service](../crates/tv-service/src).

## Add a language

For a personal language, follow the [USB import instructions](languages.md#add-a-personal-translation). To ship a language, copy [en.json](../crates/tv-ui/locales/en.json) into the same directory under the new code, translate it and rebuild. The [translation guide](languages.md) covers metadata, fonts, keyboard pages and text direction.

For new text, add the same ID in every bundled catalog. Use `Ui.t("settings")` in Slint, `i18n::t("settings")` in Rust and `{{settings}}` on the phone. Run `python3 scripts/check-locales.py` to compare IDs and placeholders with English.

Setup scrolls through the language list. It shows English and Czech first. Its extra language rows skip IDs 2–4, which belong to the navigation buttons. See [setup.rs](../crates/tv-ui/src/setup.rs) and [setup.slint](../crates/tv-ui/ui/setup.slint) before changing these targets.

## Add a setting or a page of Settings

The pages are the enum `Section` in [state.slint](../crates/tv-ui/ui/state.slint), used by Slint and Rust alike, so a wrong one does not compile. `Ui.pages` is the one table of them, in the order of the enum: the pages each one opens from, the focus ID that opens it, its title, its help line and its icon. Opening a page, Back, the path above the title and the menu at the side all read it. The six sections open from no other page. `Ui.sections` has their order, and `start` is the page with their tiles.

A focus ID selects a control within the page shown. The content of every page starts at 10. The rows of the menu at the side have IDs below zero, from `Ui.section-list` on. Use `navigation::row` for the row of a page's section, `navigation::settings` to open a page and `navigation::start` for the start of Settings.

`Ui.tiles` is the look in use. `Entries` in [settings.slint](../crates/tv-ui/ui/settings.slint) draws what a section holds as cards two by two or, with the menu at the side, as rows.

**For a single setting**, use an existing page. The switch **Go round at the end of a row** in **Look and language** shows every part:

1. Its text has the ID `wrap` in every catalog and its value is `Ui.wrap` in state.slint.
2. `Look` in settings.slint has it as the sixth of its entries, so its target is 15. `Mark.toggle` draws the switch. Outside `Entries`, a `ToggleRow` does the same.
3. In [navigation.rs](../crates/tv-ui/src/navigation.rs), `setting` subtracts 10 from the target and handles it as `(Section::Look, 5)`. The row map in `content_move` has one number for each row, which says how many controls are side by side. For `Entries`, `entries(6)` gives it in both looks.
4. [Preferences](../crates/tv-ui/src/preferences.rs) maps the saved field in `from_ui` and `apply`. A file without the field has to keep the old behavior. That is why this one is stored the other way round, as `stop_at_row_end`. An arm of `setting` that does not return is saved with `preferences::changed`. Keep system actions out of design preview.
5. `controls` in [tests/settings.rs](../crates/tv-ui/src/tests/settings.rs) has the last ID of every page. The test that walks through them fails if the new one cannot be reached or left.

**For a whole page**, follow **Screen**, which is `Section::Display`:

1. Add it to the end of `Section` and of `Ui.pages`. A test compares the two. Add an entry with `Mark.open` to the page it opens from, and give its target as `id`. `setting` needs no arm to open it. An entry in the middle moves the targets after it, also those in `Ui.pages`.
2. `Settings` in settings.slint renders the `Display` component when `Ui.section == Section.display`.
3. `setting` and `content_move` pass its focus IDs to `activate` and `navigate` in [display.rs](../crates/tv-ui/src/display.rs), because its lists change with the screen. A page with fixed rows only needs its numbers in the row map. Return the same ID where the arrows lead nowhere. With the menu at the side, `settings_move` then goes to it for Left and Up.
4. Screen keeps its lists in the `Screen` global and its choice in `display.json`. The design preview shows a sample laptop with a 4K TV and only pretends to set a mode.

Build pages from `Row`, `Card`, `ToggleRow`, `Choices` and `FocusList`. For something awaited, and for what went wrong, use `Outcome`.

Check arrow navigation and Back in both looks, Left and Up to the menu at the side, clicks, large text and a restart with an older preferences file. See `every_page_is_described_and_opens_from_the_one_above` in tests/settings.rs and `display_section_moves_through_the_sample_lists` in [tests.rs](../crates/tv-ui/src/tests.rs).

## Add a Home tile or app

**For a website**, use **All sites → Add website**. To ship a default, add a name, URL and TV mode flag to `defaults()` in [sites.rs](../crates/tv-ui/src/sites.rs). The array index supplies the color and slot. The four defaults leave the fifth slot free by design. If you fill it, update the setup copy and the test for the free place. Keep existing users’ saved lists intact.

**For a built-in app**, trace the Files tile. Home focus ID 6 becomes app index 3, which opens the media browser in the existing window.

| Home focus ID | Destination |
|---|---|
| 0–2 | Running apps, Settings, quick panel |
| 3–6 | Chrome, Video, Photos, Files |
| 7–11 | Five favorite positions |
| 12 | All sites |
| 13 | My apps, visible where Flatpak is installed or after adding a launcher with `pctv app add` |

1. Keep the labels, colors and images in `Ui.apps`, `Ui.app-colors` and `Ui.art` aligned. [home.slint](../crates/tv-ui/ui/home.slint) repeats `AppTile` with target `3 + i`. Resize or reflow the row for another tile.
2. A fifth app would collide with the first favorite at ID 7. Move the site range and **All sites** together. Update Home’s row widths, `[3, 4, 6]` and with My apps `[4, 4, 6]`, activation and return targets in [navigation.rs](../crates/tv-ui/src/navigation.rs), the site offsets in [main.rs](../crates/tv-ui/src/main.rs) and the hold checks in [menu.slint](../crates/tv-ui/ui/menu.slint) and Home.
3. Add a page to `Page` and render it in `menu.slint`. Wire the preview in `navigation::app` and the real launch in `window.on_launch`. Follow [media](../crates/tv-ui/src/media/mod.rs) for handling Back, Home and cleanup.
4. Extend the four-element status arrays, active app loop and preview close logic in `main.rs` and `navigation.rs`. For a built-in app, supply its status locally. The service’s four-byte reply has a fixed layout.

Try launching by mouse and keyboard, returning Home, opening **All sites** and moving a favorite. The existing `media_tiles_use_the_same_window_without_an_external_service` and `hold_places_edits_and_deletes_a_site` tests cover the neighboring behavior.

**To offer another app from Flathub**, add it to [catalog.json](../crates/tv-ui/src/apps/catalog.json). Take the exact ID from its page on flathub.org, and the sizes in MB and the runtime from `https://flathub.org/api/v2/summary/<ID>`. It has to run under X11. Describe it with an `about.` text in every catalog. The page has room for eight.

## Add a phone control

For a **Tab** button in the keyboard panel, add a `phone.tab` label to all bundled catalogs. Place the button beside Delete in [phone.html](../crates/tv-ui/src/phone.html).

```html
<button data-key="tab">{{phone.tab}}</button>
```

The existing button handler sends a relative POST to `/key/tab`. In [remote.rs](../crates/tv-ui/src/remote.rs), add `"tab" => Key::Tab,` to the key match in `input`. The page is embedded at compile time, so rebuild the menu and reload the phone page.

- `page()` translates and escapes the label. The keyboard panel hides its key buttons in Full text mode.
- `handle()` checks the paired cookie and the `X-PC-TV` header before queuing input on the Slint event loop. Reuse this route so revocation applies to the new button.
- `input()` sends a press and release. A tap during sleep or the countdown counts as activity and is consumed. A tap that arrives more than half a second late is dropped, see [taps.rs](../crates/tv-ui/src/remote/taps.rs). Only the four arrows repeat while held. Touchpad packets use a separate [pointer handler](../crates/tv-ui/src/remote/pointer.rs).

Pair a phone and try Tab between the two fields in **Add website**. Revoke that phone and confirm it can no longer move focus. See `pairing_loopback_preview` in [tests.rs](../crates/tv-ui/src/tests.rs).

## Extend the service protocol

[protocol.rs](../crates/tv-core/src/protocol.rs) defines both ends of a Linux abstract Unix socket named `pc-tv-port.<uid>.v2`. A named instance appends `.<PC_TV_INSTANCE>`. Each side checks the peer UID and sets 500 ms read and write timeouts. One connection carries one request and one reply. The first request byte selects the command.

| Byte | Request | Reply |
|---|---|---|
| 0 | Memory | Total then available KiB, two little-endian `u64` values |
| 1–4 | Launch Chrome, Video, Photos or Files | One result byte. Only external Chrome launch is supported here. |
| 5 | Status | Four bytes in app order. 0 missing, 1 available, 2 running. |
| 6 | Open website. Little-endian `u16` byte count followed by up to 2,048 UTF-8 bytes | One result byte |

Launch and website results are 0 for started, 1 for unavailable and 2 for failed. The menu polls 0 and 5 once per second. It launches its embedded Chrome and media views locally.

1. Add a `Request` variant, an unused command byte and a bounded decoder in `request()`. Define the corresponding client helper and reply encoding alongside it. Keep existing codes and lengths stable. For an incompatible layout, change the socket version on both ends.
2. Dispatch the variant in [tv-service’s handle function](../crates/tv-service/src/main.rs). Keep OS work in the service and validate inputs before acting. Follow `Website::parse` for URL validation.
3. Call the helper off the UI thread. Follow the polling loop in [tv-ui’s main function](../crates/tv-ui/src/main.rs) to deliver results with `upgrade_in_event_loop` and handle an unavailable service.
4. Cover round trips, unknown codes, invalid lengths and truncated replies. Run `cargo test --locked -p tv-core protocol` and the workspace suite. Restart the service while the menu is open and check that the next poll recovers.
