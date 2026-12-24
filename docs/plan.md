# PC TV implementation plan

[Requirements and decisions](requirements.md) · [Architecture](architecture.md) · [Development](development.md)

## Current release

The current version is 0.2.1, a test build. Its [notes](releases/0.2.1.md) list what is new and the known problems. It has a Debian 13 installer that needs no network and can install next to another system, a five-step setup wizard and a Slint menu running under X11 with Openbox. Home opens Chrome, Video, Photos, Files and favorite websites. Settings chooses the screen mode and installs updates. The phone remote supports pairing, touch, arrow keys and typing. The last stable release is [0.1.0](https://github.com/HackingCZE/PC_TV_port/releases/tag/v0.1.0).

The [VirtualBox measurements](handoff.md#what-was-measured) cover rendering and video. Tests on a [real laptop](https://github.com/HackingCZE/PC_TV_port/issues/1) have started. The [decision history](requirements.md#decision-history) records the original targets, including features still in development.

## Work ahead

| Area | Next steps |
|---|---|
| Installation | Finish the open points of [the installer](https://github.com/HackingCZE/PC_TV_port/issues/2), such as a live entry and swap for hibernation, and [its texts](https://github.com/HackingCZE/PC_TV_port/issues/25). Use the [real PC checklist](https://github.com/HackingCZE/PC_TV_port/issues/1) to record the laptop, TV, firmware and results. |
| Display and power | Check the [display modes](https://github.com/HackingCZE/PC_TV_port/issues/5) and the [change to the laptop panel](https://github.com/HackingCZE/PC_TV_port/issues/27) on a real TV. Check [lid behavior and wake](https://github.com/HackingCZE/PC_TV_port/issues/11) and [HDMI-CEC](https://github.com/HackingCZE/PC_TV_port/issues/12). Replace the preview of the [sound settings](https://github.com/HackingCZE/PC_TV_port/issues/13). Test the three TV behaviors below independently. |
| Playback | [Confirm the fixes from the handoff](https://github.com/HackingCZE/PC_TV_port/issues/18) and compare [windowed and fullscreen video](https://github.com/HackingCZE/PC_TV_port/issues/17) with local playback on the same hardware. |
| Apps and recovery | Check [app switching, RAM management and crash recovery](https://github.com/HackingCZE/PC_TV_port/issues/14) on the laptop. Finish [file operations, slideshows and video resume](https://github.com/HackingCZE/PC_TV_port/issues/15). |
| Phones | Verify [live edits and pairing recovery](https://github.com/HackingCZE/PC_TV_port/issues/16) with two phones. Restart the laptop and check that no phone has to pair again. |
| Settings | Track the [Settings layout](https://github.com/HackingCZE/PC_TV_port/issues/4), the [time zone](https://github.com/HackingCZE/PC_TV_port/issues/6), [optional sign-in](https://github.com/HackingCZE/PC_TV_port/issues/7), [settings lost in a power cut](https://github.com/HackingCZE/PC_TV_port/issues/23) and [small UI issues](https://github.com/HackingCZE/PC_TV_port/issues/24). Review the [new translations](languages.md) with native speakers and verify right-to-left navigation on the TV. |
| Distribution | Try the [notice about updates and the way back](https://github.com/HackingCZE/PC_TV_port/issues/3) from a version that does not start on an installed image. Verify the [developer tools](developer-mode.md) on an installed image. Track [third-party apps](https://github.com/HackingCZE/PC_TV_port/issues/9) separately. |

## Why start with the TV?

A computer may detect a connected display even while the viewer watches another input. [HDMI-CEC](https://www.kernel.org/doc/html/latest/userspace-api/media/cec/cec-intro.html) lets the TV and connected devices exchange commands. Test three capabilities independently.

1. Does the running laptop receive a distinct message when the user selects its HDMI input?
2. Which remote buttons does the TV forward to the laptop?
3. Can selecting the input wake the laptop while none of our programs are running?

Use only built-in CEC. CEC support alone cannot guarantee wake. During [sleep](https://docs.kernel.org/admin-guide/pm/sleep-states.html), applications stop running. Wake depends on hardware, firmware and the device driver. Mouse wake also depends on [USB wake support](https://docs.kernel.org/driver-api/usb/power-management.html#what-is-remote-wakeup) on the specific port.

Configure lid behavior in [systemd-logind](https://manpages.debian.org/trixie/systemd/logind.conf.5.en.html). Handle display selection, session locking and the idle timer separately. Review BIOS settings based on test results. Check battery condition and cooling with the lid closed before continuous operation.

### F19 · Power on when AC connects

Neither Debian nor Rust runs while the computer is off. Look for firmware support such as **Wake on AC**. For example, the [Dell Latitude 3120](https://www.dell.com/support/manuals/en-uk/latitude-11-3120-2-in-1-laptop/lat3120_sm/power-management?guid=guid-64342636-0550-4fe0-b456-f66831ec8bad&lang=en-us) can power on when AC connects even after a clean shutdown. Our laptop model is still unknown. Power outage recovery alone cannot establish whether it supports this behavior.

For the first test, shut down cleanly, keep the lid closed, disconnect and reconnect the adapter and check for startup and a picture on the TV. Never disconnect the adapter as a way to shut down a running laptop. Record behavior after an actual outage separately.

### F14 · Wake through the web remote

An open page can display a button even when disconnected. Losing Wi-Fi alone does not establish that the laptop is asleep. On a fresh load, either the page must be accessible while the laptop sleeps or the network request itself must wake it. Caching the page on the phone with a [service worker](https://developer.mozilla.org/en-US/docs/Web/API/Service_Worker_API) requires HTTPS on the home network. A cached page alone cannot wake the laptop.

The laptop's web service stops running during sleep. Opening a URL in a browser does not normally send a special wake packet. First check whether the wireless card's [Wake on Wireless LAN](https://wireless.docs.kernel.org/en/latest/en/users/documentation/wowlan.html) support can wake the laptop on an incoming connection to the remote's port. If the card only accepts a wake packet, an existing always-on home router with a suitable service could send the packet and make the remote available after wake. We assume no additional device for now.

Test the button on an open page, a page reload and a fresh visit after prolonged sleep separately. Verify hostname resolution, actual wake, remote loading and rejection of commands from an unpaired phone. An idle second phone must never wake the box immediately after sleep. Losing Wi-Fi or reloading while the laptop is awake must never shut it down. If web wake proves unreliable, keep mouse wake.

## F16 · Memory monitoring

Calculate usage as `100 × (1 − MemAvailable / MemTotal)` from [Linux /proc/meminfo](https://docs.kernel.org/filesystems/proc.html). This accounts for reclaimable cache. Compare the unrounded value. Exactly 75% does not start the countdown. **Close all** keeps the menu, phone service and system processes available.

The warning appears when an app in the background can be closed. Without one it would announce nothing. It waits while the screen sleeps or another program covers the menu. Programs from **My apps** are listed as staying open and never closed by themselves. If only such programs are open, a short message says that memory is low.

The countdown applies to our app management policy. If memory runs out suddenly, the [Linux kernel may act sooner](https://docs.kernel.org/admin-guide/sysctl/vm.html#oom-kill-allocating-task). Distinguish automatic closure due to RAM use from a crash so recovery does not relaunch the app.

## Fullscreen video clock

The optional Chrome clock now follows visible fullscreen video controls, including muted playback. For inaccessible controls the fallback uses input activity and the player cursor. Check embedded players and live services on the target laptop. Audio from another tab does not control the clock.

## Installation checks

Use a VirtualBox disk for the [installer image](development.md#build-the-installer-image), once blank and once with another system on it, and turn the network off. Detach the ISO and check that startup and restart reach the menu without a password or network connection after setup. Verify that saved preferences survive restart. For a hardware inventory before partitioning, use [Debian Live](https://www.debian.org/CD/live/) from USB. The PC TV download is a disk installer.

## Measurement protocol

Use WSL 2 for rules and running Linux apps. Use VirtualBox for the full installation, service startup, window management and limited-memory tests. Measure HDMI behavior, wake, power and timing on the target laptop with the TV connected and the lid closed. The table describes acceptance checks. Record the environment and observed results separately, including failures and features that are still missing.

| Test | Procedure and expected result |
|---|---|
| Typing | In Chrome and Settings, try Czech diacritics, deletion, paste, autocorrect and replacing a selection in the middle of a word. In Live mode each change appears immediately and exactly once. Full text leaves the field unchanged until sent. |
| RAM in WSL 2 | Pass 74.9%, 75% and 75.1% usage and times of 0, 29 and 30 seconds to the rules. Check recovery to 75%, protection of active apps and the five-minute delay after cancellation. Leave all real processes running. |
| RAM in VirtualBox | Open test apps in a VM with limited RAM and track actual usage. Above 75%, check the 30-second warning, gradual closure and remeasurement. Repeat with manual selection, cancellation and **Close all**, including a save prompt. Check that the menu and remote stay available. |
| Crashes and switching | Check restoration of the same window, video pause and return to the menu after a crash. A phone stays connected across menu restarts. Simulate repeated crashes and verify that restarts stop. |
| Two phones | Pair A and B separately. Move the cursor with A while adjusting the volume with B, then reverse roles. Verify both inputs take effect without handing off control. Disconnect A while holding a button. No button should stay pressed and B must keep working. |
| Access revocation | Connect both phones. Unpair A, then try a command and a fresh connection without a PIN. The box must reject both while B retains control. |
| HDMI and remote | With the laptop running, switch from another source to the laptop and back without disconnecting the cable. Record CEC messages, forwarded buttons and differences from simply turning on the TV. |
| Timer | Test 15 minutes, a custom interval, the countdown and **Never** after a restart. Repeat during Chrome playback, local video, a slideshow and file copying. Verify the full interval after pause and the saved playback position after wake. |
| Sleep | For each available mode (`s2idle`, `deep`), test selecting the correct HDMI input and clicking a connected mouse separately. Check for unwanted wake when selecting another input. |
| Resume | Check the picture, control response, HDMI audio, Wi-Fi and app state. Repeat sleep with the lid still closed. |
| Timing | Plan 10 trials per scenario. Film the command and TV in the same shot. Record time to first picture, first visible response to input, median and worst times and failure count. For mouse wake, report the wait before clicking separately. |
| Cold start and restart | Start with the TV on and the correct input selected. Measure per N02 and N03. Use [systemd-analyze](https://manpages.debian.org/trixie/systemd/systemd-analyze.1.en.html) to break down boot time and check UI readiness directly on the TV. |
| Power and load | Measure the steady-state average over 10 minutes per mode, excluding TV power draw. Record battery charging status. During playback also record CPU load, dropped frames and temperature. |
