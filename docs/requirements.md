# Requirements and decisions

These are the target behaviors agreed during planning. The [project plan](plan.md) tracks what shipped and what remains open. The [decision history](#decision-history) records Q1–Q60, including the original first-release targets.

## Operating assumptions

- The laptop stays on AC power. The battery is unreliable, so a power outage may cause loss of unsaved work.
- We expect at least 8 GB of RAM. The test laptop is an HP notebook with a Realtek RTL8723BE Wi-Fi card. Its other parts and the TV are [not recorded yet](https://github.com/HackingCZE/PC_TV_port/issues/1).
- The target system is minimal Debian without a conventional desktop. Rust provides the custom environment and control logic. Third-party apps come from Flathub and run as ordinary Linux programs.
- The graphical menu and local phone service will run separately so restarting the menu preserves phone connections. So far the menu serves the phones itself and stores their pairing, so they reconnect after it restarts. Chrome, Video, Photos and Files are built in. Other apps are installed from the menu since Q55.
- Home uses large tiles with a visible selection. The original vertical list was a prototype.

## Functional requirements

These are acceptance criteria for the target system. Some of them are not built yet, see the [project plan](plan.md#work-ahead).

| ID | Requirement | Acceptance criteria |
|---|---|---|
| F01 | One local account with administrative access and automatic login | Startup and restart go straight to the TV menu. Wake restores the last app without a lock screen or user selection. Only phone pairing requires a PIN. |
| F02 | Run on AC power with the lid closed | The TV stays active over HDMI. Closing the lid alone neither locks the session nor puts the system to sleep. The internal display stays off. |
| F03 | Sleep when idle | The default delay is 15 minutes. A custom delay in hours, minutes and seconds or **Never** survives restart. Playback (including Chrome), slideshows and file transfers prevent automatic sleep. |
| F04 | Wake with the lid closed | Prefer selecting the laptop's HDMI input on the TV if the hardware can detect it and wake. Otherwise a mouse click must suffice. Evaluate both paths separately. |
| F05 | TV remote via built-in HDMI-CEC | Use the available arrow, OK, Back, Home and Play/Pause buttons. The TV handles remote volume changes. Without CEC, use the mouse and phone. No external CEC adapter is planned. |
| F06 | Home screen and concurrent apps | One app fills the TV at a time. Home shows the menu and running apps. Selecting a running app restores its window. Back goes one step back. Exit closes the app. The final menu uses large tiles readable from the couch. |
| F07 | Settings | Users can change volume, audio output and sleep delay. HDMI is the initial default. A saved manual choice takes priority thereafter. If an output that the user chose disconnects, mute audio until it returns or the user selects another device. Without such a choice the sound follows the picture and is not muted when HDMI is unplugged (Q58). The target UI also supports changing the background and colors, and two looks of Settings: large tiles, or a menu at the side. |
| F08 | Google Chrome | Open Google Chrome, search, type and return to the menu. |
| F09 | Video | Open videos from the file manager, pause, resume and exit. Play Full HD 1080p MP4 and MKV files (H.264/AAC) and YouTube in Chrome smoothly. Support external SRT subtitles. |
| F10 | Photos and slideshows | Support JPEG, PNG and WebP. Move between photos and start or stop a folder slideshow. Default to five seconds per photo, sorted by name, on repeat. Allow interval changes and shuffle. Defer PPTX and PDF. |
| F11 | File manager | Browse local folders, USB flash drives and external drives. Open the partitions of other systems on the computer's own disks, read only. Support multiple selection, drag and drop, copy, cut and paste. On name conflicts, offer skip, rename or confirmed replacement. Confirm deletion. Defer network storage. |
| F12 | Phone pairing | On home Wi-Fi, scan a stable address from the TV's QR code or enter the displayed IP and port. The browser remembers access after entry of a one-time PIN from the TV, also across restarts. Revoke each browser's access independently. The remote works without internet access or an app installation. For the first release, availability after wake is enough. |
| F13 | Phone controls | Offer a touchpad with click, directional buttons and two keyboard modes. **Live** (default) immediately mirrors every character, deletion and edit in the selected TV field, including Chrome. **Full text** keeps the draft on the phone until the user sends it all at once. Each phone remembers its mode. Warn a second phone before it takes over live editing of the same field. Other commands remain available. Screen preview is optional. |
| F15 | Multiple phones | Paired phones simultaneously control a shared cursor and active window. The box processes commands in arrival order. Settings shows each phone's name and status. Disconnecting or revoking one phone leaves the rest connected. |
| F16 | RAM management | Above 75% RAM usage, show a TV warning listing the least recently used apps with a 30-second countdown. When time runs out, close the least recently used apps automatically. During the countdown, users can cancel, choose apps to close or close all user apps. |
| F17 | Crash recovery | Return to the menu after an app crash. Restart the menu automatically if it crashes. Stop the restart loop after repeated failures. |
| F18 | Updates | Check for PC TV's own versions automatically. Update Debian's packages only from a button (Q56). Install only after user confirmation and never restart without permission. |
| F19 | Power on with the lid closed | After a clean shutdown, disconnecting and reconnecting the AC adapter should start the laptop. It should also start when power returns after an outage. Test each behavior separately because both depend on firmware. If connecting AC cannot start the laptop, default to sleep and warn before shutdown that manual startup may be necessary. |

### High RAM usage (F16)

- Use Linux's available memory figure, which includes reclaimable cache. Cancel the countdown without closing apps if usage falls to 75% or below.
- When the countdown expires, ask background apps to close one at a time, starting with the least recently used. Recheck memory after each one. Always skip the active app, playback and file transfers during automatic cleanup.
- Manual selection stops the countdown. After cancellation, wait at least five minutes before warning again if usage stays above the threshold.
- Even with **Close all**, let users respond to save prompts. Never force-quit apps. Only the user can force a Chrome that hangs to close (Q54).

### Sleep and resume (F01, F03, F04)

- Start the full idle interval when the last activity preventing sleep pauses or ends. After wake, a paused video stays at the same position until the user resumes it.
- Show a countdown for the final 30 seconds. Any user input cancels it. Skip the countdown for shorter delays.
- If the system reliably detects that the TV turned off or switched inputs, pause media and apply the normal sleep rules.
- Going Home or switching apps pauses video. Only the user can resume it.
- Leaving a phone remote page open does not prevent sleep. Automatic background reconnection does not count as activity. Reloading the page is a separate action under F14.

### Deferred feature

**F14 · Wake from a phone.** When the laptop sleeps, the open remote page should show a large round **Wake up** button. Opening the address or reloading the page should automatically trigger the same action. Restore the remote after wake. A laptop that is already awake stays on. Waking it grants no control privileges. Test this during hardware evaluation. If unsupported, mouse wake is sufficient for the first release. F19 covers startup after a full shutdown. In standby, the default since 0.2.3, the button works. Opening the address does not wake the laptop by itself yet.

## Nonfunctional requirements

| ID | Target | Verification |
|---|---|---|
| N01 | Wake in 1–3 seconds or less | Measure from confirming the HDMI input to the first visible response to a command. For the fallback path, also measure from the mouse click. |
| N02 | Cold start in 3–5 seconds or less | Measure from connecting AC to an interactive menu on a TV that is already on. Include firmware time. Measure startup from the power button separately for comparison. |
| N03 | Restart in 3–5 seconds or less | Measure from restart confirmation to an interactive menu, including shutdown of the previous session. |
| N04 | Low idle power | Measure average laptop power at the wall, including the adapter. Choose the lowest-power mode that reliably wakes within three seconds. |
| N05 | Simple remote control | The selection is always visible. Users can navigate the main menu without precise pointing. |
| N06 | Private access | Limit remote control to the designated local network. Phones need a valid pairing to send input. An incorrect PIN must never grant access. |

Waking within three seconds takes priority over energy savings. The five-second targets for startup and restart remain, but firmware delays alone will not block the first release. We have not measured these targets on the target hardware yet. We will track RAM and CPU use at startup, in the menu and during playback. RAM usage above 75% triggers F16.

## Decision history

The rounds below preserve the order of decisions. Later rounds refine earlier ones. For example, Q39 makes phone wake conditional on hardware support.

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
| Q7 | Q20 · PIN | Display a random four-digit PIN or set a 4–8 digit code for one pairing. Show the remaining two minutes and allow manual reset after 20 seconds. Remember each browser for the TV session and allow revocation. |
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
| Q17, Q23 | Q32 · Apps | Ship a tested set of apps in the first release. Defer installing more apps from the menu. See Q55. |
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

### Round 7 · Decided December 24, 2026

| Depends on | Topic | Decision |
|---|---|---|
| Q3, Q50 | Q53 · Power button | The laptop's power button wakes PC TV from standby. It never turns the laptop off by itself. While PC TV is in use it opens the **Power** question. |
| Q30, Q43 | Q54 · Frozen Chrome | **Running apps** offers **Force close** for a Chrome that does not respond. The user has to choose it. Low memory never does. |
| Q32 | Q55 · Other apps | Install them through Flatpak, without administrator rights. PC TV does not test them and says so. |
| Q35 | Q56 · Debian updates | Update Debian's packages and Chrome only when the user presses a button, never automatically. |
| Q25 | Q57 · Time zone | Ask no online service for it. The installer takes it from the country, and the setup and Settings change it. |
| Q12, Q18 | Q58 · Sound by default | The sound follows the picture and is not muted when HDMI is unplugged. Q18 applies only to an output that the user chose. |
| Q10 | Q59 · Ads | Do not preinstall an ad blocker. |
| Q25, Q46 | Q60 · Live system | The image only installs. There is no separate live system to try PC TV from USB. |
