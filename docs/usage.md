# Using PC TV

[Install](#install) · [First start](#first-start) · [Phone remote](#pair-a-phone) · [Chrome](#chrome) · [My apps](#my-apps) · [Local media](#local-media) · [Display and sound](#display-and-sound) · [Appearance and language](#appearance-apps-and-language) · [Sleep](#sleep) · [Sign-in](#sign-in) · [Network](#network-and-bluetooth) · [Updates](#updates)

## Install

Back up everything on the laptop first, and see [what you need](../README.md#install). No internet connection is needed, because the image carries every package PC TV needs. Google Chrome is not on it. The installer downloads it when a network cable is plugged in, and otherwise the setup offers it later.

1. Write the ISO to the USB stick, for example with [balenaEtcher](https://etcher.balena.io/) or [Rufus](https://rufus.ie/) on Windows, in either of its modes. On Linux use `sudo dd if=pc-tv-<version>.iso of=/dev/sdX bs=4M status=progress conv=fsync`, where `/dev/sdX` is the whole stick. Everything on the stick is erased.
2. Plug the stick into the laptop and start it from the stick. Most laptops show a boot menu on F12, F11, F9 or Esc right after power-on. Otherwise move USB to the top of the boot order in the BIOS or UEFI settings.
3. Choose **Install PC TV**. The installer first asks for the language, the country and the keyboard layout. The time zone follows the country. With English, the list starts on United States, so choose your own. You can change the time zone later in **Settings → Look and language → Date and time**.
4. Under **Partitioning method**, choose where to install:
   - **Guided - use the largest continuous free space** installs into unallocated space and leaves the other partitions alone. The installer offers it on a full disk too, where it fails. See [Next to Windows](#next-to-windows).
   - **Guided - use entire disk** erases a whole disk. It asks which disk, listed with its size and model, and the partitioning scheme. Keep the default, **All files in one partition**.
   - **Manual** lets you change the partitions yourself.

   If no disk has 16 GB of unallocated space, the installer says so first and explains how to make room. **Continue to partitioning** goes on, **Restart the computer** lets you make room first.
5. Nothing is erased yet. The installer then shows the partition overview and asks **Write the changes to disks?**, listing what it will format. Check the list before you confirm. After that it installs on its own in 10–30 minutes.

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

## First start

After the restart PC TV starts its setup: language, time zone, network, Google Chrome, password, favorite sites and the look of Settings. Each step can be skipped. PC TV starts in the language chosen in the installer if that is one of its 11 languages, and in English otherwise.

The time zone step shows the zone in use, which the installer set from the country. Continue keeps it. To change it, choose a region and a city, or search for the city by its English name. If your city is not found, use a larger one in the same zone.

The system has one account, `tv`, with the password `pctv`. The setup offers to set your own, and you can change it later in **Settings → System → Security → Password**.

Use the arrow keys to select a menu item and press Enter or Space, or click the item.

Settings has six sections: Connection, Picture and sound, Look and language, Apps, Power and System. Most of them open further pages. Back goes up one page. The path above the title names the pages above, and a click on one of them opens it.

There are two looks. **Tiles**, the default, starts with six large tiles. **Menu on the left** keeps the sections in sight beside every page, and Left from the first column and Up from the first row lead back to them. On the volume, where Left makes it quieter, Back does. In Arabic and Urdu the menu is on the right. The setup asks for the look in its last step, and **Settings → Look and language → Layout of Settings** changes it later. The quick panel has the same look.

Select the clock in the upper-right corner to open the quick panel. It has the volume, the audio output, the connection, the phones, Settings and **Sleep or shut down**, which lets you choose between Sleep, Restart and Shut down. Back closes the panel, and so does a click beside it.

With a mouse alone, the right button or a back button on its side goes back, as Esc does, also when held. On a page in Chrome, the right button opens Chrome's own menu instead.

## Pair a phone

Choose **Settings → Connection → Phones → Pair phone** on the TV. Connect the phone to the same trusted Wi-Fi or Ethernet network. Scan the QR and enter the PIN. The QR and the address on screen both use the TV's private IPv4 address.

The installed system also shows `http://pctv.local/`, which leads to the same page and stays right when the router gives the TV another address. iPhones, computers and newer Android phones find it, older ones need the address. Use one of the two: to the browser they are different sites, so a phone paired at one has to pair again at the other. **Settings → Connection → Phones** then lists it twice, and it stays paired until both are revoked. A phone paired at the name stays paired when the address changes within the same /24 network. With two PC TVs at home the name leads to only one of them.

**Standalone Debian image.** Scan the QR or open `http://<LAN-IP>/`. HTTP leaves the PIN, session cookie and typed text unencrypted. Use only on a trusted LAN.

Enter the four-digit PIN shown beside the two-minute countdown. A new random code appears automatically when the timer expires while pairing is open. After five wrong guesses, use **Reset PIN** on the TV to unlock pairing. **Reset PIN** becomes available after 20 seconds. Success, five wrong attempts, leaving the pairing screen or expiry invalidate the PIN. Reopen pairing for another phone.

Each browser has a separate session, which lasts until you remove it in Phones, also across restarts. The remote's page is available whenever a phone is paired. While the TV sleeps it shows one large button, **Turn on**. Only in the suspend and hibernate modes of [sleep](#sleep) the network is off, and then the mouse has to wake it. The sessions are in `phones.json` in the configuration folder (usually `~/.config/pc-tv-port`), which only the user can read.

With a fixed address or HTTPS a phone stays paired as long as the address and the port stay the same.

Open **Phone name** on the remote to rename this phone. **Settings → Connection → Phones** on the TV lists the name and connection status or last activity. Remove a phone there to revoke its access.

**Live** sends cursor movement, insertions and deletions as you edit. The phone shows only what you type on it. If another phone is typing in the same field, confirm before taking over. **Full text** keeps a draft until you press **Send**. Your browser remembers the mode for this address.

Slide one finger to move the TV cursor, tap to click and slide two fingers to scroll. The two buttons beside the touchpad scroll up and down too, hold one to go on. Adjust **Sensitivity** from 25% to 300%. The original speed is 100%. The browser remembers the setting for this address. **Round trip** shows the measured time in milliseconds from sending a message to receiving a reply. This excludes the TV display refresh. The remote also supports arrows and live or batch typing. If the TV does not answer at once, the remote dims its keys and shows **Waiting…**. A tap that is half a second late is dropped, so tap again when the keys are back. Typed text is never dropped. The remote accepts only requests to the selected private IPv4 address or its own `.local` name, from its local subnet.

**Automatic reconnection.** Leave the paired browser tab open on your trusted home Wi-Fi. After an interruption it retries the original address. With dynamic HTTP on a private /24, it can also find the same TV at a new IP, switch the tab to that address and restore the selected controls and sensitivity. Keep the tab visible during recovery. The TV accepts a one-time reconnection for five minutes after the address changes. The search makes up to four passes over the original /24 and stops when the TV is verified.

If you close or reload the old page after the address changes, restart PC TV before the phone has found it, move to a different subnet or miss the recovery window, use **Pair phone** again. The same applies if the browser blocks local requests. The TV refreshes the QR automatically.

For a development build, see [pairing in WSL](development.md#phone-remote-in-wsl).

## Chrome

The Chrome tile and saved links open Google Chrome inside the PC TV window. Chrome supplies the tabs, address bar, three-dot menu, settings and profile. PC TV keeps its own profile separate from your regular desktop profile in `$XDG_DATA_HOME/pc-tv-port/chrome` (usually `~/.local/share/pc-tv-port/chrome`).

If Chrome is not installed, its tile offers to download it, about 120 MB. On a weak laptop, film with more than 30 pictures per second is not smooth in a window. Full screen is better. Protected content still needs testing on the target laptop.

Going Home pauses Chrome and keeps it in memory. The Chrome tile and app switcher resume the same session. Selecting a favorite opens another tab. To quit Chrome, choose **Running apps → Chrome → Close**. If Chrome does not respond and stays open, choose **Close** once more. PC TV then offers **Force close**, which loses unsaved work in Chrome. Otherwise the paused session lasts until you exit PC TV.

When Chrome enters fullscreen mode (F11, video or a presentation), PC TV also requests fullscreen for its outer window and hides its icon. Leaving fullscreen or returning Home restores the previous window mode. Videos keep their original aspect ratio, so different formats may still have borders. Maximizing the PC TV window keeps the icon visible.

PC TV asks for confirmation when a site opens a page in a new tab or window. This includes `target="_blank"`, `window.open()` and links to other domains that open a new tab or window. The default **No** or Esc denies the request. Press Right, then OK to allow it once. Turn on **Auto-decline new tabs and windows** below the Home and Back buttons on a paired phone to answer No automatically, including for a pending prompt. The setting is shared by all phones until PC TV exits. Turn it off to restore prompts. Links in the current tab, blank tabs you open with Ctrl+T or **New tab**, favorites, **Paste link** and tabs that Chrome restores need no confirmation. If Chrome restores several windows, PC TV asks once for each further one.

Launching Chrome from the keyboard also opens the TV toolbar. With a mouse, click the TV icon in the upper-right corner. Toolbar shortcuts open Chrome's own controls. **Paste link** opens the web address copied in Chrome in a new tab. Without a complete `http` or `https` address in the clipboard it does nothing. A change to or from TV mode closes the other Chrome first, which asks if typed text or a download would be lost.

| Control | Action |
|---|---|
| Hold Back or Esc for 0.6 seconds | Open the TV toolbar anywhere on a page or in Chrome settings. |
| Tap Back or Esc | Close suggestions, a drop-down menu or the TV toolbar. |
| ↓ or ↑ immediately after tapping Esc on a page | After dismissing suggestions, select a control below or above the field. Fall back to the tab order if none is available. |
| ↑ on the toolbar | Select the top row of tabs, marked with an orange outline. |
| ← / → on the tabs | Switch tabs immediately. |
| OK on the tabs | Return control to the current page. |
| ↓ on the tabs | Return to the last selected TV toolbar button. |
| ← / → and OK on the toolbar | Choose and confirm an action such as opening a tab, switching tabs or opening the account controls or menu. The zoom buttons make the page larger or smaller and leave the toolbar open. |
| ↓ on the toolbar | Move to the page. |
| Hold ↑ or ↓ on a page | Scroll continuously, subject to the site's scrolling behavior. |
| Arrow keys and OK on a page | Select and activate a nearby link, button or field. |
| Tab / Shift+Tab | Move to the next or previous control when a site handles arrow keys itself. |
| Home | Pause Chrome with all tabs open and return to the PC TV main menu. |

An orange outline marks the selected element on web pages. It also highlights the active suggestion if the site identifies it through ARIA. Chrome's own menus and internal `chrome://` pages retain their native appearance.

**Add website** accepts HTTP and HTTPS addresses and defaults to HTTPS if you omit the scheme. Use the on-screen or physical keyboard. Tab switches fields and Backspace deletes a character. PC TV saves favorites in `$XDG_CONFIG_HOME/pc-tv-port/sites.json` (usually `~/.config/pc-tv-port/sites.json`).

Choose **All sites** to see every saved site and add another. On a keyboard, hold Enter on a saved site, move to one of the five Home positions and press Enter to place it. Hold Esc to edit it.

With a mouse, hold the left button on a saved site for 0.6 seconds, let go and click the position. The right button cancels. Hold the right button for as long to edit the selected site, the one with the ring.

## My apps

**My apps** on Home has the Linux apps installed from [Flathub](https://flathub.org) and the programs added with [`pctv app add`](developer-mode.md#control-the-menu-with-pctv). OK starts one in full screen. The first start can take a while.

**These apps are made by others. PC TV does not test them.** Some are made for a mouse, or for the touchpad of the phone. Flatpak runs them without administrator rights and apart from the system, but several of them, such as VLC, may read and change your files.

- **Home** on the keyboard, the remote or the phone goes back to the menu and leaves the app open. A game that takes the whole keyboard for itself can keep the key. The phone's Home works there too.
- Hold **Back** or **Esc** for 0.6 seconds over an app, or **Back** on the phone, to open PC TV's bar with **Back to the app**, **Home** and **Close**. The arrows and OK work in it, and Back closes it. A short press goes to the app as always. The app gets a long one too, so an app that closes on Esc is gone before the bar opens. The first time an app is in front, PC TV says so at the top right.
- With a mouse or the phone's touchpad, PC TV's button comes up at the top right of the app as the pointer moves, and goes after three seconds. It opens the same bar. **Close** does the same as in Running apps. A game that keeps the mouse, the keyboard or the whole screen for itself can keep the button or the keys of the bar from you.
- The phone's arrows, text, touchpad and scrolling control the app in front. Text is limited to the characters of the laptop's keyboard layout, and **Live** editing does not work in apps.
- **Running apps** lists the open ones. **Close** asks an app to close, so it can save or ask something. If it is still open, choose **Close** again to end it, which loses unsaved work.
- When memory runs low, PC TV never closes these apps by itself. It says so, and you choose what to close.
- The TV does not go to sleep by itself while such an app is in front. Behind the menu it does not hold sleep back.
- An app from Flathub ends when the menu restarts or crashes.

**Add or remove apps**, the last tile, offers VLC, Kodi, Jellyfin, Shortwave, RetroArch, Moonlight, SuperTuxKart and GCompris. OK shows what an app is and the size of its download, and **Install** starts it. It goes on while you use the rest of PC TV, and **Stop** ends it. Only one runs at a time. The first app also brings shared parts, about 1 to 2 GB on the disk, which later apps can use. **Update** brings the newest version. PC TV does not update apps by itself. **Remove** keeps the settings and saved data of the app in `~/.var/app`.

Everything is installed for the TV user alone, in `~/.local/share/flatpak`. PC TV gives Flatpak the address of Flathub only when you install the first app. Other apps can be installed over SSH with `flatpak install --user flathub <ID>`. They appear here after the next start of the menu.

## Local media

**Video** and **Photos** open their respective folders. **Files** starts in your home directory. In WSL, folders under `/mnt/c/Users/$USER` are also available if your usernames match. Set `PC_TV_MEDIA_ROOT` to an absolute path to override the starting directory. You can browse folders and read files on local and already mounted drives.

**USB drives.** The installed system opens a USB drive as you plug it in and shows it by its name in the column beside the files. Open it and choose **Eject** above the files before you unplug it. Wait for the message that you can.

**Other systems on the same computer.** Partitions of the computer's own disks, such as the one of Windows, are in the same column with their name and size. OK opens one, Windows at its `Users` folder. PC TV only reads them. You can play what is there and copy from it, but change nothing. Partitions locked with BitLocker or LUKS are not shown yet, see [#67](https://github.com/HackingCZE/PC_TV_port/issues/67). After hibernation or Fast Startup of Windows its newest files can be missing.

**Copy, move and delete.** Choose **Select** above the files and mark files and folders with OK. The column on the left then has **Select all**, **Copy**, **Cut** and **Delete**. Left from the files leads there. Open the target folder and choose **Paste** above the files.

- If the name is taken, PC TV asks whether to skip the file, keep both or replace the old one. Replacing asks once more. A replaced folder goes with everything in it. The two are not merged. **Replace** is not offered where it would delete the only copy, as with a link to the folder that it would replace.
- PC TV says before it copies if the drive cannot hold a name or a file that large. FAT32 takes no file of 4 GB or more.
- **Go on in the background** or Home leaves the copying running, and the button above the files shows how far it is. PC TV does not go to sleep meanwhile. Restarting or shutting down would stop it, and that question says so.
- A copy gets its name only when it is complete, and a move deletes the originals after that. A full or unplugged drive or **Cancel** leaves the original and the old file as they were.
- Deleting is for good, there is no trash. The folders in the column on the left, your home folder and whole drives can be neither deleted nor moved.

**Videos** go on from where you left them if you like. PC TV offers it for the last 200 videos, except in the first 30 seconds and at the very end. **Subtitles** below the video lists the tracks in the file and files such as `film.srt` beside it.

**Slideshow.** Down in Photos leads to the buttons for the interval, 3 to 60 seconds, and for a random order. Up leads back to the photos.

| Control | Action |
|---|---|
| Esc or Backspace | Return to the same folder and selection from the player, or go back one step in the file browser. |
| Home | Return to the main menu. |
| Page Up / Page Down | Move to the previous or next page of eight items. |
| Space | Pause or resume playback, or start and stop the slideshow. |
| ← / → below a video | Select a button. Press OK to activate it. |
| ↑ in a video | Move to the timeline. The slider thumb grows. |
| ← / → on the timeline | Seek backward or forward 10 seconds. |
| ↓ or OK on the timeline | Return to the last selected button. |
| Click or drag on the timeline | Seek to the selected time. |
| ← / → in Photos | Show the previous or next photo. |
| ↓ / ↑ in Photos | Go to the slideshow settings and back. |

Controls fade out after three seconds without input. Move the mouse, click or press OK once to reveal them. Press OK again on the pause button to pause the video and keep the controls visible. Space works even when the controls are hidden. Advancing a slideshow does not bring the controls back.

## Display and sound

PC TV shows its picture on the TV rather than the laptop screen, at most in Full HD. The sound goes with it. Unplug the HDMI cable and both move to the laptop, plug it in and they go back to the TV. The first time PC TV moves the sound to a TV it is at full volume, so set the volume on the TV. A TV that already plays keeps its volume. After that PC TV remembers the volume of each output. **Settings → Picture and sound → Audio output** lists the outputs that are connected: the TV, the laptop, and Bluetooth or USB ones by name. The one you choose is used from then on. When it disconnects, PC TV stays silent instead of using the laptop speakers, until it is back, you choose another one or you turn the sound on yourself. **Where the picture is** goes back to following the screen. **Settings → Picture and sound → Menu sounds** sets how loud those are, or turns them off, and plays what you choose. The sound of the logo at the start has its switch beside it. The volume there and the one in the quick panel are the volume of the whole system. In both, Left and Right change it at once, OK mutes it, and with the mouse a click on the bar sets it there.

In **Settings → Picture and sound → Screen**, choose the screen, the resolution and the refresh rate from the TV's own list. Resolutions above Full HD are marked **May be slow**, because a weak laptop can draw them slowly. A new mode stays only if you choose **Keep** within 15 seconds. Otherwise the previous one comes back. PC TV remembers the mode for each screen. In WSL the Windows desktop sets the resolution.

If the TV stays black after a change, turn the laptop off and on three times in a row, each within three minutes of the last start. Hold its power button until it goes off, as a short press only opens a question that the screen does not show. If PC TV had already been running for longer, the first time does not count. PC TV then starts in Full HD, or in the best mode of a smaller screen, and asks whether to keep it.

For tests, `RES=1920x1080` in `~/pctv.env` sets that size on the first connected screen at every start. PC TV then ignores the screen and mode chosen in Settings at the start and does not follow the cable.

## Appearance, apps and language

In **Settings → Look and language → Background and colors**, choose a background (Hills at night, Sea, Forest or No image) and an accent color (Apricot, Blue, Green or Yellow). **Text size** in the same section is Small, Normal or Large. Normal is the default. **Go round at the end of a row** lets Left and Right continue on the other end of a row outside Settings.

**Settings → Apps** has what concerns Chrome, videos and photos. Two clock settings work independently. **Clock over videos and photos** keeps the time visible even after the playback controls fade out. **Clock in fullscreen Chrome** shows the time in fullscreen mode. During video playback it follows visible player controls. For players that hide their controls from the page, PC TV uses the cursor and a three-second idle timeout. Both clocks are off by default.

**Size of Chrome** makes the whole browser larger: tabs, address bar, buttons, menus and pages together. Choose 100%, 125%, 150% or 175%. The new size is used the next time Chrome starts, so open tabs stay as they are. To use it at once, close Chrome in **Running apps** and open it again. The zoom buttons on the toolbar still change only the page, on top of this size. YouTube in TV mode keeps its own size.

In **Settings → Look and language → Language and keyboard**, choose one of the 11 built-in languages or [import a personal translation through Files](languages.md#add-a-personal-translation). Arabic and Urdu use a right-to-left layout. **Date and time** in the same section has the time zone and a 12-hour or 24-hour clock. The on-screen keyboard follows your language unless you select QWERTZ or QWERTY. Use **More keys** for additional characters. The physical keyboard layout stays unchanged. PC TV applies the language immediately and passes it to Chrome at launch. Web pages, file names and saved bookmark titles retain their own content.

PC TV saves appearance, time format and keyboard preferences in `$XDG_CONFIG_HOME/pc-tv-port/preferences.json` (usually `~/.config/pc-tv-port/preferences.json`). It saves the language separately in `$XDG_CONFIG_HOME/pc-tv-port/language` (usually `~/.config/pc-tv-port/language`). Design preview (`--design`) saves neither.

## Sleep

In **Settings → Power**, set a preset, a **Custom time** or **Never**. Sleep, Restart and Shut down are beside them, and also in the quick panel. Delays over 30 seconds include a final countdown. Input cancels it. Playback and slideshows reset the idle timer. A muted video that a site embeds from another one does not. WSL blacks out the app until a click or keypress.

Sleep is a standby: the screen goes off and the laptop keeps running with its network. These wake it:

- the phone with **Turn on**, or any of its buttons
- the mouse or a key
- a short press of the laptop's power button
- a TV that connects again, because it was switched on or over to this input. Some TVs never let go of the cable and give no sign. They need CEC, see [#12](https://github.com/HackingCZE/PC_TV_port/issues/12).

While PC TV is in use, a short press of the power button opens the **Power** question with **Sleep instead**, **Shut down** and **Restart**. As with Home, Chrome and a video pause and stay open. The button never turns the laptop off by itself as long as the menu runs. When the menu has stopped or hangs, a press shuts the laptop down. After a hang that takes a second press, twenty seconds after the first. Holding the button for several seconds always cuts the power, which is up to the laptop.

While an update installs, the button does nothing. On the [sign-in](#sign-in) screen it asks only between **Restart**, **Shut down** and **Cancel**.

Standby uses more power than suspend. To suspend instead, set `PC_TV_SLEEP=suspend` in `~/pctv.env` and restart the laptop. Then only a click or a key press wakes it, in seconds.

`PC_TV_SLEEP=hibernate` saves the session to the disk. It keeps the session through a power cut but needs swap of at least the RAM size, and a click seldom wakes it. Test swap, resume and user permissions on the laptop before relying on it.

### If the laptop turned itself off

PC TV writes to the system's log when sleep starts and ends, and which kind it is. During sleep it adds the battery, the charger and the highest temperature every ten minutes. The log stays on the disk and takes at most 200 MB.

Turn the laptop on and read it in the [terminal or over SSH](developer-mode.md) before restarting again. `-b -1` means the start before this one. The commands ask for the password of the user `tv`.

```sh
sudo journalctl --list-boots
sudo journalctl -b -1 -t pctv
sudo journalctl -b -1 -n 200
grep PC_TV_SLEEP ~/pctv.env
```

The first command shows when each start began and ended, the second PC TV's own lines and the third everything that came last. If the laptop has started again since, use `-b -2` and so on.

| The log of that start | What it points to |
|---|---|
| Ends in the middle, and the battery fell while the charger was **not connected** or the battery **Discharging** | The battery ran out. |
| Ends in the middle, and the temperature rose | Overheating. The firmware can cut the power without a line in the log. |
| Ends in the middle, with nothing unusual in PC TV's lines | A freeze, a crash or a power cut. Look for `kernel` lines near the end. |
| `Power key pressed` near the end | The power button was pressed. It turns the laptop off by itself only while the menu does not run or hangs, see [Sleep](#sleep). |
| `PC TV asks systemd for poweroff` | **Shut down** was chosen in the menu. |
| `Sleep starts: suspend` or `hibernate` | The laptop slept deeper than standby, which looks off. `PC_TV_SLEEP` in `~/pctv.env` asks for it. |
| `critical temperature` | Linux turned the laptop off because of the heat. |

A sudden end can lose about the last minute. If the last line of sleep is `Sleep ends`, PC TV had woken up before it happened. Add the output to [#36](https://github.com/HackingCZE/PC_TV_port/issues/36) after removing what is private, such as names of networks.

## Sign-in

PC TV starts without asking for anything. To make it ask for the password first, set your own one in **Settings → System → Security → Password**, then open **Sign in at start** below it, type the current password and choose **At start** or **At start and after waking**. Turning it off asks for the password too. It is off by default, and refused while the password is still the one from the installation.

Until someone has signed in, the TV shows only the password screen:

- The phone can turn the screen on, but it cannot sign in, type or control anything. Keep a keyboard, a mouse or a TV remote that works as a keyboard at hand.
- The laptop's power button can turn it off or restart it without the password, after a question. Holding the button would do so anyway.
- Chrome, favorites and My apps do not open, and `pctv` commands to the menu are refused.
- From the third wrong password in a row on PC TV waits 5 seconds, then 10, 20, 40 and at most 60. Leaving the screen or restarting does not shorten that.

With **after waking**, sleep also goes to the home screen: it pauses Chrome or a video and asks the terminal and My apps to end. Apps get three seconds for that. Save your work in them first. A program that refuses to end, or was started in another way, can stay in front of the password screen.

**This keeps other people in the room, and their phones, out of the menu. It does not protect the laptop itself.** The disk is not encrypted. The TV account still logs in by itself on the first console, and only then the menu asks. Someone with a keyboard who interrupts the start there, changes the boot entry, starts from a USB drive or takes the disk out gets around it. So does a version of PC TV from before this setting. Programs that already run as `tv`, and SSH logins, are not held back either: they can delete the file named below.

**The way back.** The password is checked by a small program that belongs to Debian's PAM, `unix_chkpwd`. If that is missing or broken, nobody gets in, and the screen says so. Then, or if the menu does not take the right password:

1. Press **Ctrl+Alt+F2** on a keyboard connected to the laptop and log in as `tv` with your password. This login does not need PC TV.
2. Run `rm ~/.config/pc-tv-port/sign-in`, then `sudo reboot`.

If you have forgotten the password, start the laptop from a Debian installer on a USB drive in its rescue mode, open a shell in the installed system and run `passwd tv`.

## Device

**Settings → System → Device usage** refreshes the color-coded RAM breakdown, CPU and GPU load and disk usage every second. **Processes** below them opens the list of processes. Sort it by memory or CPU usage. In WSL, RAM, processes, CPU and disk figures describe the Linux environment. GPU load may include Windows activity on the same graphics card. A dash means the reading is unavailable.

## Network and Bluetooth

**Settings → Connection** has pages for Wi-Fi, the cable, Bluetooth, phones and the speed test. **Speed test** also shows live download and upload rates on the default IPv4 interface. In WSL these figures cover Linux traffic. They show current use and can be near zero when the network is idle.

Press **Test network** there to measure latency and estimate download and upload speeds. Only this action sends a ping to 1.1.1.1 and transfers 8 MB down and 2 MB of generated data up through [Cloudflare’s speed test endpoints](https://github.com/cloudflare/speedtest). No personal files are uploaded. Results stay in the top cards while live traffic continues below. A dash means no reading is available. Short transfers can underestimate the capacity of fast connections.

- **Wi-Fi** lists nearby networks and their advertised security. Select a network and move up to **Security**. Press OK and use Up and Down to choose between Automatic, Open, WPA-PSK, WPA2-PSK and WPA3-SAE. The selection checks compatibility with the network. The operating system negotiates the connection. Enter the password with the physical or on-screen keyboard, or leave it blank for an open or saved network. Select **Connect** to see progress and the result.
- **Bluetooth** lists paired and discoverable devices. Put the device into pairing mode and select **Scan again**. Choose a device, then select **Pair device**. If the system requests a PIN or confirmation, respond in its prompt. Windows manages connections to previously paired devices. Linux uses BlueZ for connection and disconnection. The image carries BlueZ since version 0.2.2.
- **Cable** shows the physical ports, link status and address. On Windows select the port to open Ethernet settings. On Linux select a disconnected port to activate its NetworkManager connection. Link speed describes the cable connection, not internet throughput.

Windows owns the physical radios under WSL. PC TV uses Windows APIs to discover devices, request Wi-Fi connections and initiate pairing. Windows can require [location consent for Wi-Fi access](https://learn.microsoft.com/en-us/uwp/api/windows.devices.wifi.wifiadapter.connectasync). Use Up, Down or the mouse wheel to scroll through networks, devices and running processes. Passwords start hidden and can be revealed before connecting. Native Linux uses [NetworkManager](https://networkmanager.pages.freedesktop.org/NetworkManager/NetworkManager/nmcli.html) and BlueZ. Availability depends on drivers, adapter capabilities and session permissions.

## Updates

**Settings → System → Updates** has two parts: **PC TV** itself, and **Debian and Chrome**, the system below it with its packages and the browser.

**Check for updates** reads `v`-prefixed semantic version tags from the project on GitHub, including prereleases. The installed version comes from Cargo. Private repository access uses your Git credential helper, with Git for Windows as a fallback in WSL. No token is stored in PC TV.

PC TV also checks by itself at start and after waking. Turn that off with **Automatically check for PC TV updates**. Once a new full release is out, a notice over the menu says what changed. It never offers a prerelease, which only **Check for updates** finds. The notice does not appear over videos, Chrome or a form you are filling in, but waits until you are back in the menu. **Later** hides that version until the next start.

When there is a newer version, the same button downloads and installs it, then restarts the computer into it. Each step waits for you. While it installs, a screen with the progress covers the menu and the computer does not go to sleep. Installing works from version 0.2.0-rc.3 on. Older versions only check. The button runs [update.sh](../scripts/update.sh), which compares the checksum and starts the new version once to see that it works here. Otherwise the version in use stays.

The versions are kept in `~/.local/share/pc-tv-port/releases`, the one in use and the one before. If a new version ends or hangs within half a minute three times in a row, the next start goes back to the one before, and Settings says so. A version that has run longer stays, even if it crashes later. The files of the one before stay until then. An update from 0.2.4 or older has no such way back yet. To go back to the image's own, delete the `current` link next to that folder and restart the session.

An update also carries the part of the system under PC TV: its scripts, the packages and firmware it needs and system settings. Missing packages are downloaded from Debian, which can take a few minutes. On a system installed before 0.2.2, **Check for updates** offers this part once PC TV itself is current, and so it does where the part is too old for **Debian and Chrome**. If you changed the password, the page shows a command for a keyboard instead.

### Debian and Chrome

**Debian and Chrome** updates everything else: Debian's packages, such as security fixes and new kernels, and Google Chrome. PC TV never looks for these by itself. The button looks for them, says how many packages there are and how much it downloads, and installs only after you confirm. Meanwhile the screen with the progress covers the menu, and the computer does not go to sleep. In the end PC TV asks for a restart. With **Later** the button stays **Restart the computer**.

Everything is downloaded before anything is installed, so a lost network installs nothing. If the computer loses power during the installation, press the button again once it runs. It finishes the interrupted part first. When there is too little space on the disk or in `/boot`, it says so and does not start. Settings that you changed in the system's files stay. No package is removed except kernels that Debian no longer needs, never the one in use, and Debian is not upgraded to its next release.

The button runs [update-debian.sh](../image/update-debian.sh), whose log is `/var/log/pctv-debian.log`. The packages come from Debian's servers and its security archive in `/etc/apt/sources.list`, and Chrome from Google's, which its package sets up. An update of PC TV adds Debian's servers where the installer left them out.
