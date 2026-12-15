# Implementation plan and open decisions

[Requirements](../README.md) · [Architecture, research and development workflow](architecture.md)

**The first stage is approved.** We start with VS Code, Ubuntu in WSL 2 and the project structure agreed in Q47–Q52. Later stages depend on test results.

## Why start with the TV?

A computer may detect a connected display even while the viewer watches another input. [HDMI-CEC](https://www.kernel.org/doc/html/latest/userspace-api/media/cec/cec-intro.html) lets the TV and connected devices exchange commands. Test three capabilities independently.

1. Does the running laptop receive a distinct message when the user selects its HDMI input?
2. Which remote buttons does the TV forward to the laptop?
3. Can selecting the input wake the laptop while none of our programs are running?

Use only built-in CEC. CEC support alone cannot guarantee wake. During [sleep](https://docs.kernel.org/admin-guide/pm/sleep-states.html), applications stop running. Wake depends on hardware, firmware and the device driver. Mouse wake also depends on [USB wake support](https://docs.kernel.org/driver-api/usb/power-management.html#what-is-remote-wakeup) on the specific port.

Configure lid behavior in [systemd-logind](https://manpages.debian.org/trixie/systemd/logind.conf.5.en.html). Handle display selection, session locking and the idle timer separately. Review BIOS settings based on test results. Check battery condition and cooling with the lid closed before continuous operation.

## Decision tree

### Round 1 · Confirmed December 14, 2026

| Topic | Decision | Next steps |
|---|---|---|
| Q1 · Wake | If speed and power draw conflict, prioritize reliable wake within three seconds. | Determine acceptable sleep modes, power limits and fallback behavior. |
| Q2 · Startup and restart | Measure separately. Keep the five-second target. Firmware delays alone will not block the first release. | Define release thresholds and optimize startup. |
| Q3 · Accessories | Skip the external CEC adapter. Without built-in CEC, wake by mouse and control by mouse or phone. | Test mouse clicks with the lid closed. Revisit F14 later. |
| Q4 · Idle time | Default to 15 minutes and allow any custom delay. Playback (including Chrome), slideshows and file transfers prevent sleep. | Define behavior on pause, TV shutdown and input changes, plus the countdown. |
| Q5 · Resume | Restore the last app after wake. Show the menu after startup and restart. | Address video, HDMI loss and power outages. |
| Q6 · TV remote | Target arrows, OK, Back, Home and Play/Pause. Leave volume control to the TV. | Map forwarded keys, fallbacks and Chrome behavior. |
| Q7 · Network | Use the existing home Wi-Fi for both phone and laptop. Serve a browser remote at a stable local address without internet access. | Decide address, port, pairing, PIN lifetime and multiple-phone behavior. |
| Q8 · Phone during sleep | The first release only needs to control an awake box. Test waking by opening the remote address during hardware tests per Q39. | Check F14 and network wake. |
| Q9 · Files | Start with local user folders and USB drives. | Review disk formats, network storage, name conflicts, deletion and ejection. |
| Q10 · Video | Start with Full HD 1080p, local MP4/H.264 with AAC audio and YouTube in Chrome. | Consider more codecs, subtitles, resolutions and paid services. |
| Q11 · Presentations | Include automatic photo slideshows in the first release. Defer PPTX and PDF. | Choose formats, order, intervals and a possible office document viewer. |
| Q12 · Audio | Prefer HDMI on first connection. Remember manual choices thereafter. | Handle output loss, HDMI reconnection and Bluetooth. |

### Round 2 · Confirmed December 14, 2026

| Depends on | Topic | Decision |
|---|---|---|
| Q4 | Q13 · Timer | Allow custom hours, minutes and seconds and an option to disable automatic sleep. Preserve the choice across restarts. |
| Q4, Q5 | Q14 · Pause | Restart the full interval when the last active task pauses or ends. Keep video paused after wake. |
| Q4 | Q15 · Warning | Show a countdown during the last 30 seconds before sleep. Cancel on input. Skip warnings for shorter intervals. |
| Q3, Q4 | Q16 · Leaving HDMI | When TV shutdown or an input switch is reliably detected, pause media and apply the normal timer. Avoid guessing otherwise. |
| Q5, Q6 | Q17 · Navigation | Home shows the menu and leaves the app open. Back goes one step back. Provide a separate exit action. |
| Q12 | Q18 · Output unavailable | Mute audio until the device returns or the user selects another output to avoid unexpected sound from the laptop speakers. |
| Q7, Q8 | Q19 · Address | Use one local address. Show a QR code and a fallback IP and port on the TV. |
| Q7 | Q20 · PIN | Display a one-time six-digit PIN on the TV, remember the paired browser and allow revocation. |
| Q7 | Q21 · Multiple phones | Let paired phones control the system simultaneously without handing off control (F15). |
| Q9 | Q22 · Files | On name conflicts, offer skip, rename or confirmed replacement. Confirm deletion. |
| Q10, Q11 | Q23 · Media scope | Also include MKV with H.264, external SRT subtitles and JPEG, PNG and WebP photos in the first release. |
| Q11 | Q24 · Slideshow | Default to a five-second interval, name order and repeat. Allow interval changes and shuffle. |
| Q2 | Q25 · Deployment | After WSL 2 development, test installation in VirtualBox, then boot the laptop from USB without touching Windows. Decide on a permanent installation after reviewing the results. |

### Round 3 · Confirmed December 14, 2026

| Depends on | Topic | Decision |
|---|---|---|
| Q21 | Q26 · Shared cursor | All phones control the same cursor and active window. Process commands in arrival order. |
| Q21 | Q27 · Typing | Offer two modes. Live typing immediately forwards every character, deletion and edit to the selected field. The other mode sends the entire draft at once. |
| Q20, Q21 | Q28 · Access overview | Show each phone's custom name and connection status. Allow immediate revocation for that phone alone. |
| Q13, Q21 | Q29 · Phone activity | An idle page allows sleep. After sleep it offers a large round wake button. Loading the page triggers the same action automatically. See F14. |
| Q17 | Q30 · Switching and RAM | Show one app in fullscreen mode. List running apps in the menu and restore the window when selected again. Above 75% RAM usage, start a 30-second countdown before closing the least recently used apps. Offer cancellation, manual selection and **Close all**. See F16. |
| Q14, Q17 | Q31 · Background media | Pause video when going Home or switching apps. Resume manually. |
| Q17, Q23 | Q32 · Apps | Ship a tested set of apps in the first release. Defer installing more apps from the menu. |
| Q17, Q21 | Q33 · Architecture | Separate the Rust graphical menu from the local phone service to keep phones connected across menu restarts. |
| Q17, Q25 | Q34 · Recovery | Show the menu after an app crash. Restart the menu automatically if it crashes. Stop the restart loop after repeated failures. |
| Q25 | Q35 · Updates | Check automatically. Install after user confirmation and never restart without permission. |
| Q25 | Q36 · Power outage | Prefer automatic startup when power returns if the firmware supports it. Otherwise expect manual startup. |

### Round 4 · Confirmed behavior and development details

| Depends on | Topic | Decision |
|---|---|---|
| Q27 | Q37 · Default keyboard | Start in Live mode and remember the last choice on each phone. |
| Q26, Q27 | Q38 · Concurrent edits | During live typing, warn a second phone before it takes over the same field. Other commands remain available. |
| Q8, Q29 | Q39 · Wake priority | Try phone wake during hardware tests. If unsupported, ship the first release with mouse wake. |
| Q29, Q36 | Q40 · Full shutdown | After a clean shutdown, disconnect and reconnect the AC adapter. The laptop should start with the lid closed and without pressing the power button. This depends on firmware. |
| Q30 | Q41 · RAM measurement | Use Linux's available memory figure. Cancel the countdown automatically at 75% usage or below. |
| Q30 | Q42 · Closing order | Close the least recently used background app, recheck RAM and proceed only while usage exceeds 75%. Skip the active window, playback and file transfers. |
| Q30, Q34 | Q43 · Unsaved work | Request normal closure and avoid forced termination. Show save prompts to the user even with **Close all**. |
| Q30 | Q44 · Manual intervention | Manual selection stops the countdown. After cancellation, wait at least five minutes before warning again if usage stays high. |
| Q32, Q33 | Q45 · First prototype | Use one Cargo workspace for the Rust UI and service, PipeWire with WirePlumber and NetworkManager. Evaluate Slint and Wayland in the prototype. The [architecture guide](architecture.md) covers switching costs. |
| Q25, Q33 | Q46 · Test image | Aim for a reproducible live ISO for VirtualBox and USB. During development, build, launch and measure changes quickly without rewriting the media. Q47 outlines the workflow. |

### Round 5 · Development and testing

| Depends on | Topic | Decision |
|---|---|---|
| Q25, Q46 | Q47 · Daily development | Develop in VS Code with WSL 2. Once apps and rules pass tests, install and test the full system in VirtualBox. Then test the target hardware. |
| Q33, Q45 | Q48 · Structure | Use three packages in one Cargo workspace. Put shared rules in `tv-core`, runtime state and integration in `tv-service` and simple MVVM in `tv-ui`. |
| Q30, Q45 | Q49 · RAM | Skip a dedicated simulator for now. Unit-test rules in WSL 2. Limit the Debian VM's RAM in VirtualBox and verify actual behavior. |
| Q40 | Q50 · Closed-lid operation | If connecting AC cannot start the laptop, make sleep the default for everyday use. Keep shutdown in the menu with a warning. |

### Round 6 · Confirmed for the first stage

| Depends on | Topic | Decision |
|---|---|---|
| Q47 | Q51 · Development distribution | Use the existing Ubuntu 24.04 distribution in WSL 2 for development and tests. Build and verify the target programs directly on Debian. |
| Q46, Q47 | Q52 · First VM installation | Start with the standard Debian installer ISO and add our programs using repeatable steps. After verifying this installation, build a custom image and test it separately in a clean VM. |

After testing, choose a sleep mode, verify available remote buttons and decide whether to accept any deviations from the timing targets. Resolve system recovery and the scope of the final UI before deployment.

### F19 · Power on when AC connects

Neither Debian nor Rust runs while the computer is off. Look for firmware support such as **Wake on AC**. For example, the [Dell Latitude 3120](https://www.dell.com/support/manuals/en-uk/latitude-11-3120-2-in-1-laptop/lat3120_sm/power-management?guid=guid-64342636-0550-4fe0-b456-f66831ec8bad&lang=en-us) can power on when AC connects even after a clean shutdown. Our laptop model is still unknown. Power outage recovery alone cannot establish whether it supports this behavior.

For the first test, shut down cleanly, keep the lid closed, disconnect and reconnect the adapter and check for startup and a picture on the TV. Never disconnect the adapter as a way to shut down a running laptop. Record behavior after an actual outage separately.

### F14 · Wake through the web remote

An open page can display a button even when disconnected. Losing Wi-Fi alone does not establish that the laptop is asleep. On a fresh load, either the page must be accessible while the laptop sleeps or the network request itself must wake it. Caching the page on the phone with a [service worker](https://developer.mozilla.org/en-US/docs/Web/API/Service_Worker_API) requires HTTPS on the home network. A cached page alone cannot wake the laptop.

The laptop's web service stops running during sleep. Opening a URL in a browser does not normally send a special wake packet. First check whether the wireless card's [Wake on Wireless LAN](https://wireless.docs.kernel.org/en/latest/en/users/documentation/wowlan.html) support can wake the laptop on an incoming connection to the remote's port. If the card only accepts a wake packet, an existing always-on home router with a suitable service could send the packet and make the remote available after wake. We assume no additional device for now.

Test the button on an open page, a page reload and a fresh visit after prolonged sleep separately. Verify hostname resolution, actual wake, remote loading and rejection of commands from an unpaired phone. An idle second phone must never wake the box immediately after sleep. Losing Wi-Fi or reloading while the laptop is awake must never shut it down. If web wake proves unreliable, keep mouse wake.

### F16 · Memory monitoring

Calculate usage as `100 × (1 − MemAvailable / MemTotal)` from [Linux /proc/meminfo](https://docs.kernel.org/filesystems/proc.html). This accounts for reclaimable cache. Compare the unrounded value. Exactly 75% does not start the countdown. **Close all** keeps the menu, phone service and system processes available.

The countdown applies to our app management policy. If memory runs out suddenly, the [Linux kernel may act sooner](https://docs.kernel.org/admin-guide/sysctl/vm.html#oom-kill-allocating-task). Distinguish automatic closure due to RAM use from a crash so recovery does not relaunch the app.

## Proposed stages following approval

| Stage | Work | Completion criteria |
|---|---|---|
| 0 · VS Code and WSL 2 | Create the workspace, run the service and a basic menu through WSLg, and display current WSL memory usage. Check [iteration time and separation of rules from layout](architecture.md). | The `tv-core` tests pass, including timer and RAM threshold tests. The menu receives readings from the service and redraws after a visual change. Record first and incremental build times. |
| 1 · VirtualBox installation | After stage 0 passes, install Debian on a blank virtual disk. Add our software, one account with automatic login, a graphical session, audio and networking. Keep the VM for further tests. | F01. With the installer ISO detached, the menu appears on startup and restart without a password or network connection. Test F16 with limited RAM once window management is available. |
| 2 · Hardware evaluation | Boot [Debian Live from USB](https://www.debian.org/CD/live/) without touching Windows. Identify hardware models and check sleep modes, startup on AC connection, HDMI, CEC, Wi-Fi, network wake, audio, video decoding and [Chrome compatibility](https://support.google.com/chrome/answer/95346?hl=en). | Record results as described below, including failed paths. Check F02–F05, F14, F19 and N01 as far as the hardware allows. |
| 3 · First end-to-end test | Display a vertical list of buttons in Rust. Enable app launch and switching, return to menu, audio switching, the timer, wake, RAM monitoring and crash recovery. | F03–F08, F16, F17, N01, N04 and N05. Repeat the entire test with the lid closed. |
| 4 · Media and files | Integrate a player, photo viewer and file manager. Try existing programs with the remote before building custom ones. | F09–F11. Play a video and run a folder slideshow. Test selection, move and copy with test files. Interrupt an operation and verify that the source survives. |
| 5 · Phones | Add the local service, QR code, PIN pairing, touchpad, buttons and typing. Test concurrent input in third-party apps too. | F12, F13, F15 and N06. Test wrong and reused PINs, Czech text in Chrome, two simultaneous phones and reconnection after sleep. |
| 6 · Final UI and deployment | Complete tiles and styling, save preferences and verify them after restart. Prepare updates, installation and recovery according to the approved approach. | F18 and F19. Verify update confirmation and behavior when power returns. Check first-release requirements from the couch, measure N02 and N03 on the target drive and repeat power tests. |

Candidates include Slint for the UI, a lightweight Wayland compositor for windows, PipeWire with WirePlumber for audio and NetworkManager for networking. Before choosing a compositor, test leaving fullscreen mode, switching windows and forwarding phone input to Chrome.

## Deferred investigation · Clock during web video playback

- Investigate how to detect a fullscreen video playing in the active Chrome tab. Include embedded players, muted video and cases where another tab supplies the audio.
- Try an option to show the clock only when the player controls appear, for example on mouse movement or a remote button press. Hide the clock again when the controls disappear.
- Keep the separate fullscreen Chrome clock setting. Defer automatic playback detection and visibility changes for now.

## Measurement protocol

Use WSL 2 for rules and running Linux apps. Use VirtualBox for the full installation, service startup, window management and limited-memory tests. Measure HDMI behavior, wake, power and timing on the target laptop with the TV connected and the lid closed. No measurements have been taken yet.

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
