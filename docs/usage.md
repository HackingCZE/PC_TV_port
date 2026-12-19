# Using PC TV

[Installation](../README.md#install) · [Phone remote](#pair-a-phone) · [Chrome](#chrome) · [Local media](#local-media) · [Network](#network-and-bluetooth)

## First start

Follow the [USB installation steps](../README.md#install). On Linux you can also write the ISO with `sudo dd if=pc-tv-0.1.0.iso of=/dev/sdX bs=4M status=progress conv=fsync`. Substitute your downloaded filename and the device for the whole USB stick. This erases the output device.

To boot the installer, try F12, F11, F9 or Esc just after power-on, or select USB in the firmware boot menu.

After installation, choose the menu language, connect to the network, check Chrome, set a password and choose favorite sites. You can skip steps. The time zone is currently Europe/Prague.

Use the arrow keys to select a menu item and press Enter or Space, or click the item. Select the clock in the upper-right corner to open the quick panel. In Settings, press Left to return to the sidebar. From the volume control, press Up.

## Pair a phone

Choose **Settings → Phones → Pair phone** on the TV. Connect the phone to the same trusted Wi-Fi or Ethernet network. Scan the QR and enter the PIN. The QR and the address on screen both use the TV's private IPv4 address.

**Standalone Debian image.** Scan the QR or open `http://<LAN-IP>/`. HTTP leaves the PIN, session cookie and typed text unencrypted. Use only on a trusted LAN.

Enter the four-digit PIN shown beside the two-minute countdown. A new random code appears automatically when the timer expires while pairing is open. After five wrong guesses, use **Reset PIN** on the TV to unlock pairing. **Reset PIN** becomes available after 20 seconds. Success, five wrong attempts, leaving the pairing screen or expiry invalidate the PIN. Reopen pairing for another phone. Each browser has a separate session that you can remove in Phones. Pairings survive a menu restart while the same `tv-service` keeps running. Restarting that service or rebooting the box ends them.

Open **Phone name** on the remote to rename this phone. **Settings → Phones** on the TV lists the name and connection status or last activity. Remove a phone there to revoke its access.

**Live** sends cursor movement, insertions and deletions as you edit. The phone shows only what you type on it. If another phone is typing in the same field, confirm before taking over. **Full text** keeps a draft until you press **Send**. Your browser remembers the mode for this address.

Slide one finger to move the TV cursor, tap to click and slide two fingers to scroll. Adjust **Sensitivity** from 25% to 300%. The original speed is 100%. The browser remembers the setting for this address. **Round trip** shows the measured time in milliseconds from sending a message to receiving a reply. This excludes the TV display refresh. The remote also supports arrows and live or batch typing. The remote accepts only requests to the selected private IPv4 address from its local subnet.

**Automatic reconnection.** Leave the paired browser tab open on your trusted home Wi-Fi. After an interruption it retries the original address. With dynamic HTTP on a private /24, it can also find the same TV at a new IP, switch the tab to that address and restore the selected controls and sensitivity. Keep the tab visible during recovery. The TV accepts a one-time reconnection for five minutes after the address changes. The search makes up to four passes over the original /24 and stops when the TV is verified.

If you close or reload the old page after the address changes, restart the service, move to a different subnet or miss the recovery window, use **Pair phone** again. The same applies if the browser blocks local requests. The TV refreshes the QR automatically.

For a development build, see [pairing in WSL](development.md#phone-remote-in-wsl).

## Chrome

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

Choose **All sites** to see every saved site and add another. On a keyboard, hold Enter on a saved site, move to one of the five Home positions and press Enter to place it. Hold Esc to edit it.

## Local media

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

## Appearance and language

In **Settings → Appearance**, choose a background (Hills at night, Sea, Forest or No image), an accent color (Apricot, Blue, Green or Yellow) and a text size (Small, Normal or Large). Normal is the default.

Two clock settings work independently. **Clock over videos and photos** keeps the time visible even after the playback controls fade out. **Clock in fullscreen Chrome** shows the time in fullscreen mode. During video playback it follows visible player controls. For players that hide their controls from the page, PC TV uses the cursor and a three-second idle timeout. Both clocks are off by default.

In **Settings → Language**, scroll through the 11 built-in languages or [import a personal translation through Files](languages.md#add-a-personal-translation). Arabic and Urdu use a right-to-left layout. Choose a 12-hour or 24-hour clock. The on-screen keyboard follows your language unless you select QWERTZ or QWERTY. Use **More keys** for additional characters. The physical keyboard layout stays unchanged. PC TV applies the language immediately and passes it to Chrome at launch. Web pages, file names and saved bookmark titles retain their own content.

PC TV saves appearance, time format and keyboard preferences in `$XDG_CONFIG_HOME/pc-tv-port/preferences.json` (usually `~/.config/pc-tv-port/preferences.json`). It saves the language separately in `$XDG_CONFIG_HOME/pc-tv-port/language` (usually `~/.config/pc-tv-port/language`). Design preview (`--design`) saves neither.

## Sleep

Set a preset, a custom interval or **Never**. Delays over 30 seconds include a final countdown. Input cancels it. Playback and slideshows reset the idle timer. WSL blacks out the app until a click or keypress. Native Linux requests hibernation through systemd and reports a failure if the request is rejected. Test swap, resume and user permissions on the laptop before relying on hibernation.

## Device

**Settings → Device** refreshes the color-coded RAM breakdown, CPU and GPU load, disk usage and process list every second. Sort processes by memory or CPU usage. In WSL, RAM, processes, CPU and disk figures describe the Linux environment. GPU load may include Windows activity on the same graphics card. A dash means the reading is unavailable.

## Network and Bluetooth

Open **Settings → Network** for live download and upload rates on the default IPv4 interface. In WSL these figures cover Linux traffic. They show current use and can be near zero when the network is idle.

Press **Test network** to measure latency and estimate download and upload speeds. From a network tab, press Up to reach the button. Only this action sends a ping to 1.1.1.1 and transfers 8 MB down and 2 MB of generated data up through [Cloudflare’s speed test endpoints](https://github.com/cloudflare/speedtest). No personal files are uploaded. Results stay in the top cards while live traffic continues below. A dash means no reading is available. Short transfers can underestimate the capacity of fast connections.

- **Wi-Fi** lists nearby networks and their advertised security. Select a network and move up to **Security**. Press OK and use Up and Down to choose between Automatic, Open, WPA-PSK, WPA2-PSK and WPA3-SAE. The selection checks compatibility with the network. The operating system negotiates the connection. Enter the password with the physical or on-screen keyboard, or leave it blank for an open or saved network. Select **Connect** to see progress and the result.
- **Bluetooth** lists paired and discoverable devices. Put the device into pairing mode and select **Scan again**. Choose a device, then select **Pair device**. If the system requests a PIN or confirmation, respond in its prompt. Windows manages connections to previously paired devices. Linux uses BlueZ for connection and disconnection.
- **Ethernet** shows physical ports and link status. On Windows select the port to open Ethernet settings. On Linux select a disconnected port to activate its NetworkManager connection. Link speed describes the cable connection, not internet throughput.

Windows owns the physical radios under WSL. PC TV uses Windows APIs to discover devices, request Wi-Fi connections and initiate pairing. Windows can require [location consent for Wi-Fi access](https://learn.microsoft.com/en-us/uwp/api/windows.devices.wifi.wifiadapter.connectasync). Use Up, Down or the mouse wheel to scroll through networks, devices and running processes. Passwords start hidden and can be revealed before connecting. Native Linux uses [NetworkManager](https://networkmanager.pages.freedesktop.org/NetworkManager/NetworkManager/nmcli.html) and BlueZ. Availability depends on drivers, adapter capabilities and session permissions.

## Updates

**Check for updates** reads `v`-prefixed semantic version tags from the project on GitHub, including prereleases. The installed version comes from Cargo. Private repository access uses your Git credential helper, with Git for Windows as a fallback in WSL. No token is stored in PC TV.

See [staging an update from source](development.md#stage-an-update).
