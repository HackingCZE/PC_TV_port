# PC TV port

PC TV aims to turn an older laptop into a TV box that runs with the lid closed. Select its HDMI input on the TV, choose an app within seconds, and let the laptop go to sleep when idle.

Chrome, Video, Photos and Files share one window you control with the arrow keys, a mouse or a paired phone. See the [project plan](docs/plan.md) and [architecture guide](docs/architecture.md).

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

## Install

> **Warning:** Back up everything on the laptop first. A wrong choice when partitioning erases data, and shrinking a partition can fail.

You need:

- A 64-bit (amd64) laptop or PC, ideally with 8 GB of RAM and at least 16 GB of disk space.
- A USB stick of 2 GB or more. Everything on it is erased.
- No internet connection is needed, because the image carries every package PC TV needs. Google Chrome is not on it: the installer downloads it when a network cable is plugged in, and otherwise the setup offers it later.

1. Download `pc-tv-<version>.iso` from [Releases](../../releases/latest).
2. Write it to the USB stick, for example with [balenaEtcher](https://etcher.balena.io/) or [Rufus](https://rufus.ie/) on Windows, in either of its modes, or with `sudo dd if=pc-tv-<version>.iso of=/dev/sdX bs=4M status=progress` on Linux, where `/dev/sdX` is the stick.
3. Plug the stick into the laptop and start it from the stick. Most laptops show a boot menu on F12, F11, F9 or Esc right after power-on. Otherwise move USB to the top of the boot order in the BIOS or UEFI settings.
4. Choose **Install PC TV**. The installer first asks for the language, the country and the keyboard layout. Under **Partitioning method** it then asks where to install:
   - **Guided - use the largest continuous free space** installs into unallocated space and leaves the other partitions alone. It appears only when the disk has unallocated space. See [Next to Windows](#next-to-windows).
   - **Guided - use entire disk** erases a whole disk. It asks which disk, listed with its size and model, and the partitioning scheme. Keep the default, **All files in one partition**.
   - **Manual** lets you change the partitions yourself.

   If no disk has 16 GB of unallocated space, the installer says so first and explains how to make room. **Continue to partitioning** goes on, **Restart the computer** lets you make room first.

   Nothing is erased yet. The installer then shows the partition overview and asks **Write the changes to disks?**, listing what it will format. Check the list before you confirm. After that it installs on its own in 10–30 minutes.
5. After the restart PC TV starts its setup: language, network, Google Chrome, password and favorite sites. Each step can be skipped.

The system has one account, `tv`, with the password `pctv`. The setup offers to set your own, and you can change it later in **Settings → Power → Password**. PC TV starts in the language chosen in the installer if it has it, English or Czech, and in English otherwise. The time zone follows the country.

### Next to Windows

Shrink Windows in Windows first, then install into the free space:

1. Right-click **Start** and choose **Disk Management**. Right-click **C:** and choose **Shrink Volume**. Leave at least 16 GB unallocated, more if you want to keep videos on PC TV.
2. Start the installer and choose **Guided - use the largest continuous free space**.

If BitLocker or Device Encryption is on, prepare before you shrink:

- Save the recovery key. Find it in Windows Settings or on your Microsoft account's recovery key page, or run `manage-bde -protectors -get C:` in a Command Prompt run as administrator.
- Suspend protection with `manage-bde -protectors -disable C:`, or choose **Suspend protection** on the BitLocker page in Control Panel.

Windows may ask for the recovery key once, the first time it starts after the installer changes the boot entries.

Turn off Fast Startup too. In Control Panel open **Power Options**, choose **Choose what the power buttons do**, then **Change settings that are currently unavailable**, and untick **Turn on fast startup**. With Fast Startup, Windows leaves its partition hibernated when it shuts down, and the installer then refuses to resize it.

Without BitLocker and with Fast Startup off, you can shrink Windows in the installer instead. Choose **Manual**, select the Windows NTFS partition, choose **Resize the partition** and enter the new size. Then select the **FREE SPACE** line and choose **Automatically partition the free space**.

After the installation the laptop shows a boot menu for 5 seconds, with PC TV (**Debian GNU/Linux**) first and Windows (**Windows Boot Manager**) below. Without a choice PC TV starts. If the laptop still starts Windows directly, move **debian** to the top of the boot order in the UEFI settings.

### Next to Linux or another system

Shrink one of its partitions with that system's disk tool, or with GParted from a live USB stick, and leave at least 16 GB unallocated. Encrypted and LVM partitions need their own steps. Then choose **Guided - use the largest continuous free space**. The boot menu lists the other system below PC TV.

### Remove PC TV again

Keep this order. If you delete the PC TV partitions first, the laptop may still try to start PC TV and stop at an error instead of starting Windows.

1. Make the laptop start Windows directly. Move **Windows Boot Manager** to the top of the boot order in the UEFI settings, or delete the **debian** entry in a Command Prompt run as administrator: run `bcdedit /enum firmware`, find the entry whose description is **debian**, and run `bcdedit /delete {identifier}` with its identifier. Copy the identifier carefully, because another one deletes a different boot entry.
2. Delete the PC TV partitions in the same Command Prompt. Disk Management cannot delete an EFI partition, and PC TV has its own. Run `diskpart`, then `list disk`, `select disk 0` (the disk with Windows) and `list partition`. PC TV's partitions come after the Windows partition: a **System** partition of about 1 GB, then a large one and a smaller one, together the size you freed for PC TV. For each of these three, run `select partition` with its number, then `delete partition override`. Never delete Windows' own **System** partition (100–300 MB, usually the first), its **Reserved** or **Recovery** partition, or the Windows partition. Type `exit` to leave diskpart.

   If the list shows only one **System** partition, PC TV shares it with Windows. Leave it and delete only the other two, then remove PC TV's folder from it:

   ```bat
   mountvol S: /s
   rmdir /s S:\EFI\debian
   mountvol S: /d
   ```

3. In Disk Management, right-click **C:**, choose **Extend Volume** and add the free space.

PC TV shows its picture on the TV rather than the laptop screen, at most in Full HD. The sound goes with it. Unplug the HDMI cable and both move to the laptop, plug it in and they go back to the TV. In **Settings → Display**, choose the screen, the resolution and the refresh rate from the TV's own list. Resolutions above Full HD are marked **May be slow**, because a weak laptop can draw them slowly. A new mode stays only if you choose **Keep** within 15 seconds. Otherwise the previous one comes back. If the TV stays black after a change, turn the laptop off and on three times in a row, each within three minutes of the last start. PC TV then starts in Full HD and asks whether to keep it.

## License

PC TV is released under the [MIT License](LICENSE). Its user interface uses [Slint](https://slint.dev) under the Slint Royalty-free Desktop, Mobile, and Web Applications License, the font [Inter](https://github.com/google/fonts/tree/main/ofl/inter) the [OFL](crates/tv-ui/ui/fonts/OFL.txt), and the intro sounds are listed in [CREDITS](tools/intro/CREDITS.md). Debian's packages, which the image carries, and Google Chrome, which is downloaded, come under their own licenses.

# Development

## Run in VS Code and WSL 2

Under WSLg, Slint uses XWayland because Weston can crash when you move or resize windows. If you already have Ubuntu set up and lack the X11 keyboard library, run `sudo apt install libxkbcommon-x11-0`. The target Debian build still supports Wayland. For a fresh install, see [Ubuntu setup](#ubuntu-setup).

In Ubuntu with WSLg, open the project folder with `code .` or run **WSL: Reopen Folder in WSL** in VS Code. Check that the lower-left corner shows **WSL: Ubuntu**.

1. Press **Ctrl+Shift+B** to build the project and run the service and menu. Closing the window also stops the service started by this task.
2. Run **Tasks: Run Test Task** to test the entire workspace.

Use the arrow keys to select a menu item and press Enter or Space, or click the item. Select the clock in the upper-right corner to open the quick panel. In Settings, press Left to return to the sidebar. From the volume control, press Up.

**Settings → Device** refreshes the color-coded RAM breakdown, CPU and GPU load, disk usage and process list every second. Sort processes by memory or CPU usage. In WSL, RAM, processes, CPU and disk figures describe the Linux environment. GPU load may include Windows activity on the same graphics card. A dash means the reading is unavailable.

Use `PC_TV_INSTANCE=settings-alpha bash scripts/dev.sh` to run a second copy with its own build cache, profile, settings, service socket and window title.

### Sleep

Set a preset, a custom interval or **Never**. Delays over 30 seconds include a final countdown. Input cancels it. Playback and slideshows reset the idle timer. WSL blacks out the app until a click or keypress. Native Linux asks systemd to suspend and reports a failure if the request is rejected. Suspend wakes in seconds on a click or key press. To hibernate instead, set `PC_TV_SLEEP=hibernate` in `~/pctv.env` and restart the session. Hibernation keeps the session through a power cut but needs swap of at least the RAM size, and a click seldom wakes it. Test swap, resume and user permissions on the laptop before relying on it.

### Updates

**Check for updates** reads `v`-prefixed semantic version tags from the project on GitHub, including prereleases. The installed version comes from Cargo. Private repository access uses your Git credential helper, with Git for Windows as a fallback in WSL. No token is stored in PC TV.

When there is a newer version, the same button downloads and installs it, then restarts the computer into it. Each step waits for you. `scripts/update.sh`, which the button runs, compares the checksum and starts the new version once to see that it works here. Otherwise the version in use stays. The versions are kept in `~/.local/share/pc-tv-port/releases`, the one in use and the one before. To go back to the image's own, delete the `current` link next to that folder and restart the session.

`bash scripts/package.sh` builds the two files a GitHub release needs for this: `target/pc-tv-<version>-amd64.tar.gz` and its `.sha256`. GitHub runs it too: a pushed tag `v<version>`, the same as in `Cargo.toml`, tests and builds that package and the ISO and publishes a test release, see `.github/workflows/build.yml`. The package also carries the part of the system that belongs to root, see `image/system.sh`: PC TV's scripts, the packages they need and system settings. `scripts/update.sh` applies it with `sudo /opt/pctv/update-system.sh <version>`, which downloads that release itself and takes nothing but a version. On a system installed before 0.2.2, **Check for updates** offers this part once PC TV is current. If the password was changed, run `sudo ~/.local/share/pc-tv-port/current/tv-ui --system` instead. Other Debian packages are updated separately.

### Pair a phone

Choose **Settings → Phones → Pair phone** on the TV. Connect the phone to the same trusted Wi-Fi or Ethernet network. Scan the QR and enter the PIN. The QR and the address on screen both use the TV's private IPv4 address.

**Standalone Debian image.** Scan the QR or open `http://<LAN-IP>/`. HTTP leaves the PIN, session cookie and typed text unencrypted. Use only on a trusted LAN.

**Automatic reconnection.** Leave the paired browser tab open on your trusted home Wi-Fi. After an interruption it retries the original address. With dynamic HTTP on a private /24, it can also find the same TV at a new IP, switch the tab to that address and restore the selected controls and sensitivity. Keep the tab visible during recovery. The TV accepts a one-time reconnection for five minutes after the address changes. The search makes up to four passes over the original /24 and stops when the TV is verified.

If you close or reload the old page after the address changes, restart PC TV, move to a different subnet or miss the recovery window, use **Pair phone** again. The same applies if the browser blocks local requests. The TV refreshes the QR automatically.

**WSL development.** Local HTTP shares port 80 with IIS. Open `http://<LAN-IP>/pc-tv/` or scan the QR. The Windows HTTP service must already be reachable on your trusted LAN. HTTP leaves pairing and control traffic unencrypted.

For automatic DHCP updates within one trusted private /24, reserve `http://*:80/pc-tv/` once for the Windows user via [HTTP.sys URL ACL](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/netsh-http). This [weak wildcard](https://learn.microsoft.com/en-us/windows/win32/http/routing-incoming-requests) covers the path across host addresses. Check for conflicts and remove any superseded PC TV reservation for the specific IP. Put the subnet alone, for example `192.168.1.0/24`, in `$XDG_CONFIG_HOME/pc-tv-port/phone-http-ip` inside WSL. For named development instances the config directory is `$HOME/.cache/pc-tv-<instance>/config/pc-tv-port`. Restart once. The helper checks the destination IP, Host header and client subnet. A different subnet needs explicit configuration.

For a fixed address, keep the exact IP in that file and reserve only `http://<LAN-IP>:80/pc-tv/`. Remove the file and restart to return to HTTPS.

**HTTPS** is the development default without that file. Transfer the public `pc-tv-root.crt` from the PC to your phone over a trusted channel and enable trust for it. WSL development exports it to `target/pc-tv-root.crt`. Never transfer `phone-identity.pem`. If the LAN IP changes, remove the old trust and repeat with the new certificate. The default WSL address is `https://<LAN-IP>/`. Allow only the helper on TCP 443 from your trusted local subnet for this mode.

WSL NAT requires Windows Rust with MSVC and the Windows SDK. Run `bash scripts/dev.sh --pair-phone` to build the Windows helper and open pairing. The script makes no firewall or URL reservation changes. `PC_TV_PHONE_PORT` controls the internal WSL listener. Native development outside the installed image defaults to HTTPS on 8443.

Enter the four-digit PIN shown beside the two-minute countdown. A new random code appears automatically when the timer expires while pairing is open. After five wrong guesses, use **Reset PIN** on the TV to unlock pairing. **Reset PIN** becomes available after 20 seconds. Success, five wrong attempts, leaving the pairing screen or expiry invalidate the PIN. Reopen pairing for another phone. Each browser has a separate session, which lasts until you remove it in Phones, also across restarts. The remote's page is available whenever a phone is paired and the laptop is awake. During sleep its network is off, so wake it with the mouse first. The sessions are in `phones.json` in the configuration folder, which only the user can read.

Slide one finger to move the TV cursor, tap to click and slide two fingers to scroll. Adjust **Sensitivity** from 25% to 300%. The original speed is 100%. The browser remembers the setting for this address. **Round trip** shows the measured time in milliseconds from sending a message to receiving a reply. This excludes the TV display refresh. The remote also supports arrows and live or batch typing. The remote accepts only requests to the selected private IPv4 address from its local subnet.

### Network and Bluetooth

Open **Settings → Network** for live download and upload rates on the default IPv4 interface. In WSL these figures cover Linux traffic. They show current use and can be near zero when the network is idle.

Press **Test network** to measure latency and estimate download and upload speeds. From a network tab, press Up to reach the button. Only this action sends a ping to 1.1.1.1 and transfers 8 MB down and 2 MB of generated data up through [Cloudflare’s speed test endpoints](https://github.com/cloudflare/speedtest). No personal files are uploaded. Results stay in the top cards while live traffic continues below. A dash means no reading is available. Short transfers can underestimate the capacity of fast connections.

- **Wi-Fi** lists nearby networks and their advertised security. Select a network and move up to **Security**. Press OK and use Up and Down to choose between Automatic, Open, WPA-PSK, WPA2-PSK and WPA3-SAE. The selection checks compatibility with the network. The operating system negotiates the connection. Enter the password with the physical or on-screen keyboard, or leave it blank for an open or saved network. Select **Connect** to see progress and the result.
- **Bluetooth** lists paired and discoverable devices. Put the device into pairing mode and select **Scan again**. Choose a device, then select **Pair device**. If the system requests a PIN or confirmation, respond in its prompt. Windows manages connections to previously paired devices. Linux uses BlueZ for connection and disconnection.
- **Ethernet** shows physical ports and link status. On Windows select the port to open Ethernet settings. On Linux select a disconnected port to activate its NetworkManager connection. Link speed describes the cable connection, not internet throughput.

Windows owns the physical radios under WSL. PC TV uses Windows APIs to discover devices, request Wi-Fi connections and initiate pairing. Windows can require [location consent for Wi-Fi access](https://learn.microsoft.com/en-us/uwp/api/windows.devices.wifi.wifiadapter.connectasync). Use Up, Down or the mouse wheel to scroll through networks, devices and running processes. Passwords start hidden and can be revealed before connecting. Native Linux uses [NetworkManager](https://networkmanager.pages.freedesktop.org/NetworkManager/NetworkManager/nmcli.html) and BlueZ. Availability depends on drivers, adapter capabilities and session permissions.

Install `curl` and `iputils-ping` for the manual test. Native Linux controls also need `network-manager`, `bluez` and their services.

### Appearance and language

In **Settings → Appearance**, choose a background (Hills at night, Sea, Forest or No image), an accent color (Apricot, Blue, Green or Yellow) and a text size (Small, Normal or Large). Normal is the default.

Two clock settings work independently. **Clock over videos and photos** keeps the time visible even after the playback controls fade out. **Clock in fullscreen Chrome** shows the time in fullscreen mode. During video playback it follows visible player controls. For players that hide their controls from the page, PC TV uses the cursor and a three-second idle timeout. Both clocks are off by default.

In **Settings → Language**, choose Czech or English, a 12-hour or 24-hour clock, and a QWERTZ or QWERTY layout for the PC TV on-screen keyboard. The physical keyboard layout stays unchanged. PC TV applies the language immediately and passes it to Chrome at launch. Web pages, file names and saved bookmark titles retain their own content.

PC TV saves appearance, time format and keyboard preferences in `$XDG_CONFIG_HOME/pc-tv-port/preferences.json` (usually `~/.config/pc-tv-port/preferences.json`). It saves the language separately in `$XDG_CONFIG_HOME/pc-tv-port/language` (usually `~/.config/pc-tv-port/language`). Design preview (`--design`) saves neither.

To add a language, copy [en.json](crates/tv-ui/locales/en.json) into the same directory under a new name. For Slovak, use `sk.json`, set `code` to `sk`, `name` to `Slovenčina` and `locale` to `sk_SK`. Translate the values in `strings`, keeping the IDs and placeholders such as `{day}`. Restart PC TV to see the language in the menu. Missing strings fall back to English. For a standalone deployment, point `PC_TV_LOCALES_DIR` at the translations directory. Czech and English are also built into the app.

### Chrome

Install Google Chrome and Xvfb (`sudo apt install xvfb`). Video smoothness and protected content playback still need testing on the target laptop.

The Chrome tile and saved links open Google Chrome inside the PC TV window. Chrome supplies the tabs, address bar, three-dot menu, settings and profile. PC TV keeps its own profile separate from your regular desktop profile in `$XDG_DATA_HOME/pc-tv-port/chrome` (usually `~/.local/share/pc-tv-port/chrome`).

Going Home pauses Chrome and keeps it in memory. The Chrome tile and app switcher resume the same session. Selecting a favorite opens another tab. To quit Chrome, choose **Running apps → Chrome → Close**. Otherwise the paused session lasts until you exit PC TV.

When Chrome enters fullscreen mode (F11, video or a presentation), PC TV also requests fullscreen for its outer window and hides its icon. Leaving fullscreen or returning Home restores the previous window mode. Videos keep their original aspect ratio, so different formats may still have borders. Maximizing the PC TV window keeps the icon visible.

PC TV asks for confirmation when a site opens a page in a new tab or window. This includes `target="_blank"`, `window.open()` and links to other domains that open a new tab or window. The default **No** or Esc denies the request. Press Right, then OK to allow it once. Turn on **Auto-decline new tabs and windows** below the Home and Back buttons on a paired phone to answer No automatically, including for a pending prompt. The setting is shared by all phones until PC TV exits. Turn it off to restore prompts. Links in the current tab and blank tabs you open with Ctrl+T or **New tab** need no confirmation.

Launching Chrome from the keyboard also opens the TV toolbar. With a mouse, click the TV icon in the upper-right corner. Toolbar shortcuts open Chrome's own controls.

| Control | Action |
|---|---|
| Hold Back or Esc for 0.6 seconds | Open the TV toolbar anywhere on a page or in Chrome settings. |
| Tap Back or Esc | Close suggestions, a drop-down menu or the TV toolbar. |
| ↓ or ↑ immediately after tapping Esc on a page | After dismissing suggestions, select a control below or above the field. Fall back to the tab order if none is available. |
| ↑ on the toolbar | Select the top row of tabs, marked with an orange outline. |
| ← / → on the tabs | Switch tabs immediately. |
| OK on the tabs | Return control to the current page. |
| ↓ on the tabs | Return to the last selected TV toolbar button. |
| ← / → and OK on the toolbar | Choose and confirm an action such as opening a tab, switching tabs or opening the account controls or menu. |
| ↓ on the toolbar | Move to the page. |
| Hold ↑ or ↓ on a page | Scroll continuously, subject to the site's scrolling behavior. |
| Arrow keys and OK on a page | Select and activate a nearby link, button or field. |
| Tab / Shift+Tab | Move to the next or previous control when a site handles arrow keys itself. |
| Home | Pause Chrome with all tabs open and return to the PC TV main menu. |

An orange outline marks the selected element on web pages. It also highlights the active suggestion if the site identifies it through ARIA. Chrome's own menus and internal `chrome://` pages retain their native appearance.

**Add website** accepts HTTP and HTTPS addresses and defaults to HTTPS if you omit the scheme. Use the on-screen or physical keyboard. Tab switches fields and Backspace deletes a character. PC TV saves favorites in `$XDG_CONFIG_HOME/pc-tv-port/sites.json` (usually `~/.config/pc-tv-port/sites.json`).

### Local media

**Video** and **Photos** open their respective folders. **Files** starts in your home directory. In WSL, folders under `/mnt/c/Users/$USER` are also available if your usernames match. Set `PC_TV_MEDIA_ROOT` to an absolute path to override the starting directory. You can browse folders and read files on local and already mounted drives. Copy, move and delete are still pending.

| Control | Action |
|---|---|
| Esc or Backspace | Return to the same folder and selection from the player, or go back one step in the file browser. |
| Home | Return to the main menu. |
| Page Up / Page Down | Move to the previous or next page of eight items. |
| Space | Pause or resume playback, or toggle a slideshow with a five-second interval. |
| ← / → below a video | Select a button. Press OK to activate it. |
| ↑ in a video | Move to the timeline. The slider thumb grows. |
| ← / → on the timeline | Seek backward or forward 10 seconds. |
| ↓ or OK on the timeline | Return to the last selected button. |
| Click or drag on the timeline | Seek to the selected time. |
| ← / → in Photos | Show the previous or next photo. |

Controls fade out after three seconds without input. Move the mouse, click or press OK once to reveal them. Press OK again on the pause button to pause the video and keep the controls visible. Space works even when the controls are hidden. Advancing a slideshow does not bring the controls back.

The **PC TV: testovací média** (test media) task uses the local `target/test-media` directory. To repeat the graphical test, save the [MDN clip](https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.mp4) as `Videos/Květina.mp4` and [three photos from scikit-image](https://github.com/scikit-image/scikit-image/tree/v0.24.0/skimage/data) in `Pictures` under that directory. Git excludes these files.

```bash
PC_TV_MEDIA_ROOT="$PWD/target/test-media" cargo test -p tv-ui play_local_media_in_one_window -- --ignored
```

### Design preview

In VS Code, choose **Tasks: Run Task → PC TV: náhled designu** (design preview) or run `cargo run --locked -p tv-ui -- --design`. The preview uses sample data and shows app mockups when you select tiles. It skips the service and external apps and does not save websites. Press F5 for the RAM warning, F6 for sleep, F7 for shutdown, F8 for five phone screens (use the arrow keys to switch) and F9 for pairing.

Appearance changes in preview last until you close the menu. System settings, the preview player, preview file operations, phone controls, the QR code, PIN and countdowns are visual prototypes. They leave the laptop's audio, network and power settings unchanged.

Slint loads shared components from [widgets.slint](crates/tv-ui/ui/widgets.slint) and colors and state from [state.slint](crates/tv-ui/ui/state.slint). [menu.slint](crates/tv-ui/ui/menu.slint) arranges the pages on a 16∶9 canvas. Live Chrome fills the window and redraws at the new resolution on resize. The UI combines icons from the supplied design with [original landscape scenes](crates/tv-ui/ui/scenes). [Inter](https://github.com/google/fonts/tree/main/ofl/inter) uses the [OFL license](crates/tv-ui/ui/fonts/OFL.txt). To capture screenshots in `target/`, run `cargo test -p tv-ui render_design -- --ignored` under WSLg.

### Test appearance changes

The [integration test](crates/tv-ui/tests/appearance.rs) selects a background with the arrow keys, restarts PC TV and compares the rendered result. It uses a temporary profile and private display. Install `xvfb` and `xauth` in Linux first.

```bash
cargo test --locked -p tv-ui --test appearance -- --ignored
```

For visual checks under WSLg, run `cargo test --locked -p tv-ui --bin tv-ui render_preferences -- --ignored`. It saves large-text previews of the settings, backgrounds and media clocks in `target/`.

### Run from a terminal

From the project root, run the workspace tests and start the service and menu.

```bash
export CARGO_TARGET_DIR="$HOME/.cache/pc-tv-port/target"
cargo test --workspace --locked
bash scripts/dev.sh
```

### Build the installer image

`scripts/build-iso.sh` builds `target/pc-tv.iso`. The image is the Debian 13 network installer with PC TV and the installer's answers added. It installs a system that boots straight into the menu.

```bash
sudo apt install xorriso apt-utils   # once
bash scripts/build-iso.sh
```

Run it in the same Ubuntu as the rest. The first run downloads the Debian installer, about 800 MB, and keeps it in `~/.cache/pc-tv-port/iso`. Every run also downloads the packages of `image/packages.txt` with all their dependencies, about 330 MB, and puts them on the image, so that the installation needs no network. The image is then about 1.1 GB.

The image starts with **Install PC TV**, which asks only how to partition: into free space next to another system, on a whole disk, or manually. It erases nothing before you confirm the changes. For the test bench, `PC_TV_BENCH=1 bash scripts/build-iso.sh` adds an SSH server, the files in `target/test-media` as sample videos and photos, and the **Automatic install** entry, which erases the first disk without asking. Use that image only in a virtual machine with a blank disk.

The installation needs no network. With a connection it also downloads Google Chrome, and without one the setup offers Chrome later. It has one account, `tv` with the password `pctv`, which the first-run setup offers to change. The answers are in `image/preseed.cfg`, the steps after the installation in `image/install.sh` and the session in `image/session.sh`.

The time zone follows the country chosen in the installer. Changing it later in Settings is planned and not built yet.

To install in VirtualBox, attach the image to a machine with a blank disk and one processor core. The Debian installer hangs at 13 % with two cores. Raise the count after the installation.

### Ubuntu setup

On a fresh Ubuntu 24.04 installation, install stable [Rust via rustup](https://rustup.rs/) and the following dependencies inside Ubuntu.

```bash
sudo apt update
sudo apt install build-essential pkg-config libssl-dev libxkbcommon-dev libxkbcommon-x11-0 libfontconfig1-dev libwayland-dev fonts-dejavu-core
sudo apt install --no-install-recommends libmpv-dev
rustup component add clippy rustfmt
```

Install [Google Chrome for Linux](https://www.google.com/chrome/) separately using its Ubuntu or Debian DEB package. The menu reports missing apps when you try to launch them. Build artifacts go into the Linux cache, so the project can stay on the Windows drive. RAM readings refer to the WSL distribution.

## Operating assumptions

- The laptop stays on AC power. The battery is unreliable, so a power outage may cause loss of unsaved work.
- We expect at least 8 GB of RAM. The exact laptop, TV, graphics hardware and drive models are still unknown.
- The target system is minimal Debian without a conventional desktop. Rust will provide the custom environment and control logic. Third-party apps will run as ordinary Linux programs.
- The graphical menu and local phone service will run separately so restarting the menu preserves phone connections. The first release will include preinstalled apps. Installing additional apps from the menu is deferred.
- The initial navigation design calls for a vertical list of buttons with a clear selection. Tiles and visual refinements are part of the target design.

## Functional requirements

These are acceptance criteria for the target system. Some features are still in development or available only in preview.

| ID | Requirement | Acceptance criteria |
|---|---|---|
| F01 | One local account with administrative access and automatic login | Startup and restart go straight to the TV menu. Wake restores the last app without a lock screen or user selection. Only phone pairing requires a PIN. |
| F02 | Run on AC power with the lid closed | The TV stays active over HDMI. Closing the lid alone neither locks the session nor puts the system to sleep. The internal display stays off. |
| F03 | Sleep when idle | The default delay is 15 minutes. A custom delay in hours, minutes and seconds or **Never** survives restart. Playback (including Chrome), slideshows and file transfers prevent automatic sleep. |
| F04 | Wake with the lid closed | Prefer selecting the laptop's HDMI input on the TV if the hardware can detect it and wake. Otherwise a mouse click must suffice. Evaluate both paths separately. |
| F05 | TV remote via built-in HDMI-CEC | Use the available arrow, OK, Back, Home and Play/Pause buttons. The TV handles remote volume changes. Without CEC, use the mouse and phone. No external CEC adapter is planned. |
| F06 | Home screen and concurrent apps | One app fills the TV at a time. Home shows the menu and running apps. Selecting a running app restores its window. Back goes one step back. Exit closes the app. The final menu uses large tiles readable from the couch. |
| F07 | Settings | Users can change volume, audio output and sleep delay. HDMI is the initial default. A saved manual choice takes priority thereafter. If the output disconnects, mute audio until it returns or the user selects another device. The target UI also supports changing the background and colors. |
| F08 | Google Chrome | Open Google Chrome, search, type and return to the menu. |
| F09 | Video | Open videos from the file manager, pause, resume and exit. Play Full HD 1080p MP4 and MKV files (H.264/AAC) and YouTube in Chrome smoothly. Support external SRT subtitles. |
| F10 | Photos and slideshows | Support JPEG, PNG and WebP. Move between photos and start or stop a folder slideshow. Default to five seconds per photo, sorted by name, on repeat. Allow interval changes and shuffle. Defer PPTX and PDF. |
| F11 | File manager | Browse local folders, USB flash drives and external drives. Support multiple selection, drag and drop, copy, cut and paste. On name conflicts, offer skip, rename or confirmed replacement. Confirm deletion. Defer network storage. |
| F12 | Phone pairing | On home Wi-Fi, scan a stable address from the TV's QR code or enter the displayed IP and port. The browser remembers access after entry of a one-time PIN from the TV, also across restarts. Revoke each browser's access independently. The remote works without internet access or an app installation. For the first release, availability after wake is enough. |
| F13 | Phone controls | Offer a touchpad with click, directional buttons and two keyboard modes. **Live** (default) immediately mirrors every character, deletion and edit in the selected TV field, including Chrome. **Full text** keeps the draft on the phone until the user sends it all at once. Each phone remembers its mode. Warn a second phone before it takes over live editing of the same field. Other commands remain available. Screen preview is optional. |
| F15 | Multiple phones | Paired phones simultaneously control a shared cursor and active window. The box processes commands in arrival order. Settings shows each phone's name and status. Disconnecting or revoking one phone leaves the rest connected. |
| F16 | RAM management | Above 75% RAM usage, show a TV warning listing the least recently used apps with a 30-second countdown. When time runs out, close the least recently used apps automatically. During the countdown, users can cancel, choose apps to close or close all user apps. |
| F17 | Crash recovery | Return to the menu after an app crash. Restart the menu automatically if it crashes. Stop the restart loop after repeated failures. |
| F18 | Updates | Check automatically. Install only after user confirmation and never restart without permission. |
| F19 | Power on with the lid closed | After a clean shutdown, disconnecting and reconnecting the AC adapter should start the laptop. It should also start when power returns after an outage. Test each behavior separately because both depend on firmware. If connecting AC cannot start the laptop, default to sleep and warn before shutdown that manual startup may be necessary. |

### High RAM usage (F16)

- Use Linux's available memory figure, which includes reclaimable cache. Cancel the countdown without closing apps if usage falls to 75% or below.
- When the countdown expires, ask background apps to close one at a time, starting with the least recently used. Recheck memory after each one. Always skip the active app, playback and file transfers during automatic cleanup.
- Manual selection stops the countdown. After cancellation, wait at least five minutes before warning again if usage stays above the threshold.
- Even with **Close all**, let users respond to save prompts. Never force-quit apps.

### Sleep and resume (F01, F03, F04)

- Start the full idle interval when the last activity preventing sleep pauses or ends. After wake, a paused video stays at the same position until the user resumes it.
- Show a countdown for the final 30 seconds. Any user input cancels it. Skip the countdown for shorter delays.
- If the system reliably detects that the TV turned off or switched inputs, pause media and apply the normal sleep rules.
- Going Home or switching apps pauses video. Only the user can resume it.
- Leaving a phone remote page open does not prevent sleep. Automatic background reconnection does not count as activity. Reloading the page is a separate action under F14.

### Deferred feature

**F14 · Wake from a phone.** When the laptop sleeps, the open remote page should show a large round **Wake up** button. Opening the address or reloading the page should automatically trigger the same action. Restore the remote after wake. A laptop that is already awake stays on. Waking it grants no control privileges. Test this during hardware evaluation. If unsupported, mouse wake is sufficient for the first release. F19 covers startup after a full shutdown.

## Nonfunctional requirements

| ID | Target | Verification |
|---|---|---|
| N01 | Wake in 1–3 seconds or less | Measure from confirming the HDMI input to the first visible response to a command. For the fallback path, also measure from the mouse click. |
| N02 | Cold start in 3–5 seconds or less | Measure from connecting AC to an interactive menu on a TV that is already on. Include firmware time. Measure startup from the power button separately for comparison. |
| N03 | Restart in 3–5 seconds or less | Measure from restart confirmation to an interactive menu, including shutdown of the previous session. |
| N04 | Low idle power | Measure average laptop power at the wall, including the adapter. Choose the lowest-power mode that reliably wakes within three seconds. |
| N05 | Simple remote control | The selection is always visible. Users can navigate the main menu without precise pointing. |
| N06 | Private access | Limit remote control to the designated local network. Phones need a valid pairing to send input. An incorrect PIN must never grant access. |

Waking within three seconds takes priority over energy savings. The five-second targets for startup and restart remain, but firmware delays alone will not block the first release. We have no measurements from the target hardware yet. We will track RAM and CPU use at startup, in the menu and during playback. RAM usage above 75% triggers F16.
