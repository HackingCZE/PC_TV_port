# Extending PC TV

[Language](#add-a-language) · [Settings](#add-a-settings-section) · [Home](#add-a-home-tile-or-app) · [Phone](#add-a-phone-control) · [Service protocol](#extend-the-service-protocol)

Start with the [development setup](development.md). Use `--design` for layout and keyboard navigation. Run `bash scripts/dev.sh` for persistence, Chrome, phone pairing and service requests.

Most changes start in [tv-ui](../crates/tv-ui). Slint draws the screen and forwards input. Rust owns navigation and actions. Put shared rules and wire formats in [tv-core](../crates/tv-core/src) and service handlers in [tv-service](../crates/tv-service/src).

## Add a language

1. Copy [en.json](../crates/tv-ui/locales/en.json) to `crates/tv-ui/locales/sk.json`. Set `code` to `sk`, `name` to `Slovenčina` and `locale` to `sk_SK`. The filename stem must match the code. Codes and locales accept ASCII letters, digits, hyphens and underscores.
2. Translate the values in `strings`. Keep IDs and placeholders such as `{weekday}`, `{month}` and `{day}`. For new UI text, add the same ID in [English](../crates/tv-ui/locales/en.json) and [Czech](../crates/tv-ui/locales/cs.json). Use `Ui.t("settings")` in Slint, `i18n::t("settings")` in Rust and `{{settings}}` on the phone.
3. Restart the menu and choose **Settings → Language**. Change languages on an open page and restart to check the saved choice. [i18n.rs](../crates/tv-ui/src/i18n.rs) stores the code, falls back to English for missing strings and displays `?` for unknown IDs. Without a saved choice PC TV starts in the language whose `code` matches the system's `LANG`, which the installer sets, and otherwise in English.
4. For a build running away from the source tree, copy the JSON files to the target and set `PC_TV_LOCALES_DIR` to that directory before launching `tv-ui`. Only Czech and English are embedded. Neither the ISO nor the update package carries extra catalogs.

**First setup** has two fixed rows. To add languages there, change the loop and the `1 - i` mapping in [setup.slint](../crates/tv-ui/ui/setup.slint) together with selection and navigation in [setup.rs](../crates/tv-ui/src/setup.rs). Keep English first and reserve separate focus IDs for the buttons. ID 2 already means Back.

Run `cargo test --locked -p tv-ui i18n`. The catalog comparison covers the two built-ins. Compare the new file’s keys and placeholders with English as well.

## Add a Settings section

Settings has ten sections, 0 to 9. A section index selects the panel. A focus ID selects a control within the screen. IDs 0–9 are the rows of the sidebar, and the content of every section starts at 10.

**For a single setting**, use an existing section. The switch **Go round at the end of a row** in **Power** shows every part:

1. Its text has the ID `wrap` in both catalogs and its value is `Ui.wrap` in [state.slint](../crates/tv-ui/ui/state.slint).
2. `Power` in [settings.slint](../crates/tv-ui/ui/settings.slint) draws it as a `ToggleRow` with target 15.
3. In [navigation.rs](../crates/tv-ui/src/navigation.rs), `setting` subtracts 10 from the target and handles it as `(8, 5)`. The row map in `settings_move` has one number for each row, which says how many controls are side by side. Power has `&[3, 1, 1, 1, 1]`.
4. [Preferences](../crates/tv-ui/src/preferences.rs) maps the saved field in `from_ui` and `apply`. A file without the field has to keep the old behavior. That is why this one is stored the other way round, as `stop_at_row_end`. At its end, `setting` saves sections 1–3 and 8 with `preferences::changed`. Keep system actions out of design preview.

**For a whole section**, follow **Display**, the last one:

1. The translated title and the icon have the same index in `Ui.sections` and `Ui.symbols`.
2. `Settings` in settings.slint renders the `Display` component when `Ui.section == 9`.
3. `setting` and `settings_move` pass its focus IDs to `activate` and `navigate` in [display.rs](../crates/tv-ui/src/display.rs), because its lists change with the screen. A section with fixed rows only needs its numbers in the row map.
4. Display keeps its lists in the `Screen` global and its choice in `display.json`. The design preview shows a sample laptop with a 4K TV and only pretends to set a mode.

The sidebar is full. An eleventh section would have the index 10, which is already the first control of the content, and its row would not fit the canvas. Move the content to higher IDs first. They are used in settings.slint, navigation.rs and every module that handles a section.

Check arrow navigation, Left back to the sidebar, clicks, large text and a restart with an older preferences file. See `dashboard_sections_and_shared_volume` and `display_section_moves_through_the_sample_lists` in [tests.rs](../crates/tv-ui/src/tests.rs).

## Add a Home tile or app

**For a website**, use **All sites → Add website**. To ship a default, add a name, URL and TV mode flag to `defaults()` in [sites.rs](../crates/tv-ui/src/sites.rs). The array index supplies the color and slot. The four defaults leave the fifth slot free by design. If you fill it, update the setup copy and the test for the free place. Keep existing users’ saved lists intact.

**For a built-in app**, trace the Files tile. Home focus ID 6 becomes app index 3, which opens the media browser in the existing window.

| Home focus ID | Destination |
|---|---|
| 0–2 | Running apps, Settings, quick panel |
| 3–6 | Chrome, Video, Photos, Files |
| 7–11 | Five favorite positions |
| 12 | All sites |
| 13 | My apps, visible after adding a launcher with `pctv app add` |

1. Keep the labels, colors and images in `Ui.apps`, `Ui.tiles` and `Ui.art` aligned. [home.slint](../crates/tv-ui/ui/home.slint) repeats `AppTile` with target `3 + i`. Resize or reflow the row for another tile.
2. A fifth app would collide with the first favorite at ID 7. Move the site range and **All sites** together. Update Home’s `[3, 4, 6]` row widths, activation and return targets in [navigation.rs](../crates/tv-ui/src/navigation.rs), the site offsets in [main.rs](../crates/tv-ui/src/main.rs) and the hold checks in [menu.slint](../crates/tv-ui/ui/menu.slint) and Home.
3. Add a page to `Page` and render it in `menu.slint`. Wire the preview in `navigation::app` and the real launch in `window.on_launch`. Follow [media](../crates/tv-ui/src/media/mod.rs) for handling Back, Home and cleanup.
4. Extend the four-element status arrays, active app loop and preview close logic in `main.rs` and `navigation.rs`. For a built-in app, supply its status locally. The service’s four-byte reply has a fixed layout.

Try launching by mouse and keyboard, returning Home, opening **All sites** and moving a favorite. The existing `media_tiles_use_the_same_window_without_an_external_service` and `hold_places_edits_and_deletes_a_site` tests cover the neighboring behavior.

## Add a phone control

For a **Tab** button in the keyboard panel, add a `phone.tab` label to both catalogs. Place the button beside Delete in [phone.html](../crates/tv-ui/src/phone.html).

```html
<button data-key="tab">{{phone.tab}}</button>
```

The existing button handler sends a relative POST to `/key/tab`. In [remote.rs](../crates/tv-ui/src/remote.rs), add `"tab" => Key::Tab,` to the key match in `input`. The page is embedded at compile time, so rebuild the menu and reload the phone page.

- `page()` translates and escapes the label. The keyboard panel hides its key buttons in Full text mode.
- `handle()` checks the paired cookie and the `X-PC-TV` header before queuing input on the Slint event loop. Reuse this route so revocation applies to the new button.
- `input()` sends a press and release. A tap during sleep or the countdown counts as activity and is consumed. Only the four arrows repeat while held. Touchpad packets use a separate [pointer handler](../crates/tv-ui/src/remote/pointer.rs).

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
