# Handoff: render performance and the test image

State on 2026-12-15, branch `render-performance` (six commits on top of `e9174c6`, not merged, not pushed).

## Open tasks

### 1. Measure Chrome against the number of CPU cores

Chrome paints pages and decodes video on the CPU inside Xvfb, so its frame rate depends on the cores it gets. So far only one and two cores were measured, and only with H.264 clips. The expectation that six cores run smoothly where two do not is untested.

- Run the same page and video with 1, 2, 4 and 6 cores: `VBoxManage modifyvm pc-tv --cpus N` with the machine powered off.
- Read the frame rate from the overlay. Use YouTube at 1080p as well as the local test clips, because YouTube sends VP9 or AV1, which cost far more than H.264.
- The overlay shows frames per second and milliseconds per frame only. For this task it should also show how much CPU the session gets, for example the core count and the total load, so one screenshot holds the whole result. That part is not built.
- Record the results in a table in this file or in `docs/plan.md`.

### 2. Chrome still shrinks after leaving the maximized or fullscreen state

Reported by the user in the VirtualBox machine, with YouTube: after going from the large state back to the normal one for the first time, Chrome draws as a small window in the top-left corner and the rest of the screen stays black.

- Three guards exist in `crates/tv-ui/src/chrome/display.rs`: `Display::pin` on a resize request, on a fullscreen state message and on a changed geometry, plus `Display::pin_changed` once a second from `run` in `chrome.rs`.
- A test page that calls `requestFullscreen` and leaves with Esc behaves correctly in the machine. The YouTube case was not reproduced by me, so the cause is not confirmed.
- Open questions: whether "maximize" means YouTube's fullscreen button, a double click on Chrome's tab strip or the VirtualBox window, and whether Chrome's X window really shrinks or Chrome only draws smaller inside a full-size window. `xwininfo` or `xdotool` on the Xvfb display (its number is in the `Xvfb` command line) would tell.
- The existing test `chrome_video_controls_and_native_frames` covers fullscreen and back but did not catch this.

### 3. Overlay toggle in Settings

The frame readout is switched by the `PC_TV_FPS` environment variable only. It should be a toggle in Settings that is saved with the other preferences.

- State: `Ui.fps-on` and `Ui.fps` in `crates/tv-ui/ui/state.slint`, drawn in `menu.slint`.
- The frame counter (`FrameMeter` in `main.rs`) is attached when the backend is created, so it has to be attached always and only shown on demand, or the toggle needs a restart.
- `chrome/surface.rs` cuts a hole for the overlay when the surface is created, based on `fps_on()`. A toggle has to recreate that surface.
- Follow the existing toggles: `ToggleRow` in `settings.slint`, the id in `navigation.rs`, the field in `preferences.rs`, both locale files.

### Smaller items

- The square-corner flag (commit `94f57b2`) measured no gain and has no Settings switch. Revert it unless it is wanted as a style.
- The wallpaper bitmaps are 1920x1080. Other window sizes scale them with nearest neighbour, which looks jagged.
- The installer image uses the login `tv` / `pctv` and enables SSH. Change both before it leaves the test bench.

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

# Installer image, written to target/pc-tv.iso
bash scripts/build-iso.sh
```
