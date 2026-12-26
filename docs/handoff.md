# Handoff: render performance and the test image

Notes from 2026-12-15 to 2026-12-17, before version 0.1.0. The work is merged. The [plan](plan.md) tracks what is open now.

## Open tasks

### 1. Chrome frame rate does not follow the CPU above four cores

Measured on 2026-12-16 with `scripts/bench-vm.sh`, see "Core count benchmark" below. Menu and local video are smooth on one core. Chrome is the only slow part, and two things limit it:

- **Windowed Chrome stops at about 35 frames per second** with four and with six cores, while the processor is 40 to 55 % busy. The likely limit, read from the code: the page fetched frames with a timer of 25 ms, so at most 40 per second. Now the worker wakes the page for each frame (`Outbox` in `chrome.rs`). On the laptop, measured on 2026-12-25, this made no clear difference: 25 instead of 23 pictures per second in a window, because the processor is the limit there, see [#17](https://github.com/HackingCZE/PC_TV_port/issues/17).
- **Fullscreen Chrome reaches about 50 of 60 frames per second** with four or six cores and drops to about 28 with one. Two cores gave 50 with H.264 and between 28 and 49 with VP9 in two runs.
- **YouTube never played 1080p in the test.** The player chose 480p with one and two cores and 720p with four and six, although the page asks for 1080p. So the YouTube rows below understate the cost of 1080p. The local VP9 clip is the closer stand-in.

Not decided: hand web video to the local player (see "Things that did not work").

### 2. The whole menu window shrinks after Chrome leaves fullscreen: fix not confirmed

Seen in the VirtualBox machine on YouTube: after an exit from fullscreen the picture covers only the top-left 1280x720 of the screen and the rest stays black. It is the menu window itself that shrinks, not Chrome inside it. The earlier guards on Chrome's window in `chrome/display.rs` could not help.

- Cause: in the TV session only the openbox rule made the window fullscreen. The window did not know that it was, so `Browser::fullscreen` in `chrome.rs` switched fullscreen on for Chrome's video and off again afterwards, which dropped the window to its default size.
- Fix from 2026-12-16: `image/session.sh` exports `PC_TV_FULLSCREEN=1` and `main` in `main.rs` then asks for fullscreen itself. `Browser::fullscreen` then leaves the window alone. The menu fills the screen in the machine with this build. The exit from fullscreen on YouTube was not yet tried.
- The test machine runs this build from `~/bench/tv-ui` through `~/.xinitrc`. Undo with `echo 'exec /opt/pctv/session.sh' > ~/.xinitrc`. The installed `/opt/pctv` is unchanged and needs a new image or a copy.

### 3. Frame readout: switch in Settings

- The readout is switched in Settings under [Developer](developer-mode.md) (`fps.show`, id 11 in `Section::Developer`) and saved with the other preferences. `PC_TV_FPS=1` still forces it on at the start. The frame counter is always attached now (`select_renderer`).
- Over fullscreen Chrome the page from before fullscreen showed around the text, because the hole left in the native surface was larger than the box. The box now fills the hole exactly (`menu.slint`, `chrome/surface.rs`). The surface is made again when the switch changes.
- The user tried the switch, the readout over fullscreen Chrome and the rows going round, and reports that they work (2026-12-17).

### 3b. Clock over players nested in frames of other sites: fixed

The clock follows the player controls through `chrome/player.js`, unchanged since `f787c20`. On a streaming site that nests its player the clock stays over the video, because the player sits in a frame of another site inside a frame, and the script only reaches frames directly below a tab. Found on 2026-12-16 with a temporary log:

- Calling `Target.setAutoAttach` on each attached session reaches the nested frame, and the clock then follows the overlay there. But the video stopped loading. The player refuses to run when it notices developer tools, and `Runtime.enable` on its frame is the likely trigger. Not confirmed, it could also be the attaching itself.
- Without `Runtime.enable` the page's reports through `Runtime.addBinding` do not arrive at all.
- A guess inside the app, "no input for five seconds and the picture moves", does not work: the picture changed about 30 times a second while playing and still about 12 times while paused.

All three tries were taken out again.

In place since then, and confirmed by the user on that site: Chrome announces its playback state to the desktop for the media keys (MPRIS, `org.mpris.MediaPlayer2.chromium.instance<pid>`), and that covers every frame without touching the page. `playing` in `chrome.rs` asks it once a second through `busctl` on a thread of its own. The clock leaves when the page script says so, or when Chrome plays and no key or pointer event came for five seconds (`OVERLAY`). Seen in the test machine: the name is there and answers `Paused` for a paused video.

### 3d. Rows go round

Left and right go round to the other end of a row on Home, "All sites", "My apps", the running apps, the quick panel, the alerts and the demo file pages (`ring` in `navigation.rs`). Settings and the site form keep their own rules. A switch in **Settings → Look and language** turns it off (`wrap`, saved as `stop_at_row_end`).

### 3c. Key hints

The Files page, the browser bar and the tab strip drew their key hints as plain text. They use the `Hints` component now, like every other page. Seen on the Files page.

### 4. Installer that asks its questions

Decided by the user on 2026-12-16 and done in 0.2. The installer asks for the language, the country, the keyboard layout and the partitioning. The account name and the password are still fixed in `image/preseed.cfg`, and the setup offers to change the password. See [Build the installer image](development.md#build-the-installer-image).

### 5. YouTube for televisions

Built on 2026-12-16 and tried in the test machine: the YouTube tile opens `https://www.youtube.com/tv`, YouTube's interface for televisions. Checked there: the first screen of the television interface loads and the switch to the plain site works. Playing a video and signing in were not tried.

- YouTube serves that page to televisions only. `run` in `chrome.rs` starts Chrome with `--user-agent` set to a PlayStation 4 (`TV_AGENT`) for that address, in the profile `chrome-tv`. Google does not support this and may close it. A Samsung television name was sent back to the desktop site. Cobalt 26 in the name was reported to stop every video after 45 seconds.
- Changing one tab's name inside the plain Chrome did not work: a service worker answers the request, so the DevTools `Fetch` domain never sees it.
- Only one Chrome runs at a time. `Browser::open` asks the other kind to close first. The sign-in of the television profile is separate from the plain one.
- The bar has a tile that switches between the two (`mode.tv`, `mode.web`), and a "TV mode" label sits at the top right. The orange focus ring is off on that page.
- A machine with an existing `sites.json` keeps its old YouTube address.
- Address and new tab in TV mode open the plain Chrome, because Google's search turns the television name away.
- Another tile sends F11 for Chrome's own fullscreen. The television interface has no button for it. Not tried on a playing video yet.

### 6. YouTube stopped every video within a minute: fixed

The DevTools pipe makes Chrome report `navigator.webdriver`, and YouTube then ends playback: "Something went wrong" after about a minute on the plain site and right after the advertisement on the television page. `run` in `chrome.rs` now passes `--disable-blink-features=AutomationControlled`. The user confirmed more than a minute of playback with it. Chrome warns about that switch in a bar, which the policy file written by `image/install-chrome.sh` hides (`/etc/opt/chrome/policies/managed/pctv.json`, copied by hand into the test machine).

### 7. Stuttering sound in the test machine: change not confirmed

The user heard music on YouTube stutter and seemingly doubled. PipeWire counted 90 underruns on the sound output of the virtual machine. One Chrome and one audio stream were running, so nothing played twice. The machine now has `~/.config/wireplumber/wireplumber.conf.d/51-vm-audio.conf` with `api.alsa.period-size = 1024` and `api.alsa.headroom = 8192`, the usual settings for a virtual sound card. Whether it helps is not confirmed, and it is not in the image. Real hardware should not need it.

### 8. Favorites with TV mode, focus ring switch and site icons

Built on 2026-12-16. Seen in the test machine: the five default tiles show their sites' icons, and the form shows both switches. Saving a favorite with a switch set and opening it was not tried.

- A favorite (`Bookmark` in `sites.rs`) carries `tv` and `ring`. TV mode follows the favorite, not the address. An older `sites.json` loads with `tv` off and the ring on.
- Defaults: YouTube in TV mode without the ring, then Netflix, Disney+ and HBO Max in the plain Chrome, and the fifth place free. The wizard's last step saves these or no sites at all. Those services use DRM. How they play without a graphics chip is not measured. In TV mode they will probably refuse the PlayStation name.
- The ring is switched off by address: `sites::show` fills `chrome::RING_OFF` and `focus.js` compares the page address with that list (`pcTvRingOff`). A running Chrome keeps the list it started with.
- The form has two switches under the colours (`panels.slint`, ids 53 and 54 in `navigation.rs`).
- The form's "Get icon" button (id 55, `sites::preview_icon`) fetches the icon of the typed address at once and shows it on the preview tile. Tried in the test machine with seznamzpravy.cz. Without an icon a message says so and the tile keeps its colour.
- Icons sit on a white plate, because many are drawn dark for a light browser tab.
- Any icon format is turned into a bitmap (`icons::bitmap`): what the `image` crate cannot read, SVG above all, is drawn by Chrome without a window and photographed (`drawn_by_chrome`). Of up to eight icons a site names, the largest wins, and one under 32 pixels is taken when there is nothing better. Tried in WSL: seznam.cz, github.com, wikipedia.org, idnes.cz and YouTube give an icon, example.org has none.
- `icons.rs` fetches a site's icon once with `wget`, from the favorite's page, then the site's front page, then `/favicon.ico`. It keeps a 160 pixel PNG in `~/.cache/pc-tv-port/icons/`. An empty file there marks a site without a usable icon, which then keeps its letter. Delete the file to try again.

### 9. Home places, "All sites", placing, editing and deleting

Built on 2026-12-16 and seen in the test machine: the home screen with five places and the "All" tile, the "All sites" page, the placing mode after a held OK and the form after a held Back. Putting a site into a place and deleting one were checked by the test `hold_places_edits_and_deletes_a_site` only.

- The home screen has five places for sites and a sixth tile that opens "All sites" (`Page::Sites`, `Sites` in `panels.slint`). The row no longer scrolls. "Add site" moved to the end of "All sites".
- A site's place is its `slot` in `sites.json`, 0 to 4. A file without any gets them for its first five sites on load. A new site takes the first free place.
- OK held for 0.6 s on a site picks it up (`Ui.moving`). The home screen then lets only the five places be reached. OK puts it there, and a site already there takes the mover's old place or leaves the home screen (`sites::place`).
- Back held on a site opens the form filled in (`Ui.editing`, `sites::edit`). Save keeps the row and the place. Delete removes the site without asking again and leaves its place free (`sites::remove`).
- While a site is being placed, the rest of the home screen is dimmed, the five places are outlined and the ring on the landing place is orange. A line above the row says which site it changes places with (`home.slint`). The hints for holding a key show only on a saved site.
- An address typed without `http://` or `https://` is completed on save (`sites::complete_address`): https where the site answers on it, http where only that answers, https when nothing answers. Tried in the test machine with `127.0.0.1:8000`, which was saved as http.
- A site tile acts when OK or Back comes up, so a short press and a held one can be told apart (`menu.slint`). Key repeats of a held key are dropped. The left mouse button held on a tile does what a held OK does (`SiteTile` in `home.slint`). The right one is pressed and let go as Esc (`sleep::back_button`), so holding it edits.

### Smaller items

- The orange focus ring now hides together with a fullscreen player's controls (`pcTvRing` in `chrome/focus.js`, called from `player.js`). Checked by the existing tests only, not on YouTube.

- The square-corner flag (commit `94f57b2`) measured no gain and has no Settings switch. Revert it unless it is wanted as a style.
- The wallpaper bitmaps are 1920x1080. For other window sizes `wallpaper.rs` scales each one once, smoothly and off the UI thread, and keeps the last four. A 4K one takes 25 MB. The result was not looked at on a 4K screen yet.
- The test bench image enables SSH with the login `tv` / `pctv`. Keep it isolated. The normal image leaves SSH off and requires a changed password before enabling it in Developer settings.

## What was measured

| Change | Before | After |
|---|---|---|
| Home at 1920x1080, moving focus, WSL | 95 ms per UI tick | 16 ms |
| Chrome frame capture at 1920x1080, WSL | 33 ms | 7 ms |
| Home in the VirtualBox machine, release build | 29.7 ms with OpenGL on a virtual GPU | 2.1 ms with the software renderer |
| First Chrome start after boot, VirtualBox | 17.8 s | 1.7 s |

Chrome in the VirtualBox machine with H.264 clips at 1920x1080:

| Clip | Cores | Mode | Frames shown |
|---|---|---|---|
| 30 fps | 1 | windowed | 27 of 30 |
| 30 fps | 1 | fullscreen | 30 of 30 |
| 60 fps | 1 | windowed | 36 of 60 |
| 60 fps | 1 | fullscreen | 47 of 60 |
| 60 fps | 2 | fullscreen | 57 of 60 |

YouTube at 1080p in the same machine, reported by the user: 15 to 28 frames per second with VP9, 6 to 8 at 4K.

### Core count benchmark

`bash scripts/bench-vm.sh` on 2026-12-16, release build, 1920x1080, software renderer, ten seconds per reading. Chrome values are frames per second, windowed / fullscreen. The clips and the YouTube video (Big Buck Bunny) run at 60 frames per second.

| Cores | Menu tick, median / p95 | Local video tick, median / p95 | Local video CPU | Chrome canvas | Chrome H.264 | Chrome VP9 | Chrome YouTube | CPU with Chrome |
|---|---|---|---|---|---|---|---|---|
| 1 | 16 / 16 ms | 18 / 24 ms | 62 % | 17 / 12 | 12 / 27 | 10 / 28 | 13 / 23 at 480p | 96 to 100 % |
| 2 | 16 / 17 ms | 18 / 23 ms | 48 % | 27 / 33 | 30 / 50 | 23 / 28 | 25 / 32 at 480p | 59 to 89 % |
| 4 | 20 / 69 ms | 17 / 23 ms | 26 % | 35 / 34 | 33 / 51 | 34 / 40 | 36 / 46 at 720p | 51 to 65 % |
| 6 | 17 / 25 ms | 17 / 22 ms | 20 % | 35 / 34 | 34 / 46 | 35 / 47 | 36 / 50 at 720p | 39 to 49 % |

- The Chrome values count pictures that changed, because Slint and Chrome only draw on a change. They are frames delivered, to be read against the rate of the source, not a drawing speed. YouTube serves 480p at 30 frames per second, so 23 to 32 there is close to the full rate. The rate of the local clips was not checked. Frames dropped by the decoder are not counted anywhere yet.
- A UI tick is requested every 16 ms, so 16 to 18 ms means no delay.
- The menu's p95 jumped once with four cores here and once with six in an earlier run (249 ms). It looks like a single late tick after start, not a steady cost.
- YouTube's timeline advanced ten seconds in 10.0 to 10.3 seconds in every run but one (11.6 with two cores), so the network did not stall playback.
- Chrome shows its first picture 1.4 to 1.9 seconds after the first start and 0.3 to 0.6 seconds after later ones.
- One run per core count. A trial run with two cores gave VP9 fullscreen 49 instead of 28, so single values can be off by that much.

### Local player against Chrome at 1080p and 60 frames per second

2026-12-16, H.264 clip, ten seconds of the timeline, frames dropped as libmpv counts them. `measure_video_playback` plays in the window. `measure_stream` in `media/video.rs` plays without a window, so it leaves out the cost of drawing.

| Cores | Test | Frames dropped of 600 | Time in `Player::render` |
|---|---|---|---|
| 2 | in the window, 1920x1080 | 27 to 67 in three runs | not measured |
| 2 | no window, 1920x1080 | 17 to 30 in four runs | 8.2 to 8.7 ms per frame |
| 2 | no window, 1280x720 | 0 to 1 in three runs | 7.5 to 7.6 ms per frame |
| 1 | no window, 1920x1080 | 62 to 94 in two runs | not measured |

- The first two runs after a start with two cores dropped 82 and 104 frames. Later runs did not repeat that.
- Chrome in fullscreen delivered about 50 of 60 pictures per second with two cores and about 27 with one, counted as changed pictures, so the two columns are not the same measure.
- With two cores the local player loses 5 to 11 % of the frames in the window. Chrome is not far behind there. With one core the local player is clearly ahead.
- YouTube through libmpv was not measured. The `yt-dlp` of Debian 13 (2025.04.30) fails on YouTube with "The page needs to be reloaded". A current `yt-dlp` is needed in the image.

## Things that did not work

- **Forcing H.264 on YouTube.** A page script that reports VP9 and AV1 as unsupported applied only in some runs. YouTube then picked AV1 at 144p and showed a playback error. The Chrome switch `--disable-features=Dav1dVideoDecoder,VpxVideoDecoder,FFmpegDecodingVP8` reaches Chrome but changes nothing. Both are removed.
- **OpenGL renderer in WSL and in virtual machines.** It runs on the CPU there and is slower than Slint's software renderer. `select_renderer` in `main.rs` skips virtual graphics drivers.
- **Square corners.** No measurable gain.

The proposed real fix for web video is to hand fullscreen video to the local player (mpv with `yt-dlp`), where H.264 can be requested and Chrome's drawing is skipped. It is not started.

## Environment notes

- **WSL display.** When Linux windows carry the title prefix `[WARN:COPY MODE]`, WSLg is on its slow path and large windows lag or stay blank. Check with `grep use_gfxredir /mnt/wslg/weston.log` (0 means broken). Clear it with `wsl.exe -d Ubuntu --system -- sh -c 'kill $(pgrep -x weston)'`, which closes all Linux windows. Even when healthy, WSLg makes the app wait longer per frame as the window grows: about 18 ms at 1280x720, 25 ms at 1920x1080 and 38 ms at 2560x1440.
- **Tools.** `xorriso` is installed in the WSL Ubuntu for the image build.

## Test machine

- VirtualBox machine `pc-tv`, 10 GB disk, 4 GB RAM, 2 cores, installed from `target/pc-tv.iso` with the automatic boot entry.
- Sound card: AC97. With the default HDA card the guest never played audio, which froze every video.
- The Debian installer hangs at 13% with two cores. Install with one core, then raise the count.
- Login `tv` / `pctv`, `ssh -p 2222 tv@127.0.0.1` from Windows.
- Switches in `/home/tv/pctv.env`: screen size, renderer, `PC_TV_FPS`, `PC_TV_CHROME_FLAGS`. Apply with `sudo systemctl restart getty@tty1`.
- Left in the machine: `~/Videos/t1080.mp4` and `~/Videos/bbb1080.mp4`, a test page `~/Videos/t.html` (served with `python3 -m http.server 8000` in that folder) and `ffmpeg`.

## Commands

```bash
# Development run in WSL, frame readout on
bash scripts/dev.sh

# Timing tests, window size optional
PC_TV_TEST_SIZE=1920x1080 cargo test --locked -p tv-ui --bin tv-ui measure_pointer_response -- --ignored --nocapture
PC_TV_MEDIA_ROOT=$PWD/target/test-media cargo test --locked -p tv-ui --bin tv-ui measure_video_playback -- --ignored --nocapture
cargo test --locked -p tv-ui --bin tv-ui measure_chrome_playback -- --ignored --nocapture

# Timing tests in the VirtualBox machine per core count, from Git Bash on Windows.
# Results go to target/bench/results.txt.
VBOXMANAGE=/path/to/VBoxManage.exe bash scripts/bench-vm.sh 1 2 4 6

# Installer image of the test bench, written to target/pc-tv.iso
PC_TV_BENCH=1 bash scripts/build-iso.sh
```
