# Architecture and development without reinstalling

[Requirements and decisions](requirements.md) · [Project plan](plan.md) · [Extending PC TV](extending.md)

The installed system runs a menu and a service that share a Rust library. The [development guide](development.md#run-in-vs-code-and-wsl-2) covers VS Code and WSL 2.

## Three development and test environments

1. **VS Code and WSL 2.** The editor runs on Windows. The [WSL extension](https://code.visualstudio.com/docs/remote/wsl) runs Linux tools in the selected distribution, which also needs Rust and Cargo. [WSLg](https://learn.microsoft.com/en-us/windows/wsl/tutorials/gui-apps) displays the Slint window on the Windows desktop. When built with both protocols, Slint uses X11 through XWayland under WSL because Weston can crash during window operations over Wayland. Develop the rules, service, menu and communication between them here. The VM covers automatic login and the entire graphical session.
2. **Debian in VirtualBox.** Once the WSL tests pass, install from an ISO, once onto a blank virtual disk and once next to another system. Test startup without the installation media, the entire session and memory management. Keep the installation and a baseline snapshot for repeat tests.
3. **Laptop and TV.** Install next to Windows or on a whole disk. The image has no live system, so nothing can be tried without installing. This is where we can assess HDMI, the TV remote, wake behavior, power and video performance on the target hardware.

## How to test a change

| Change | Where to check it | Steps to repeat |
|---|---|---|
| Color, layout, label or button size | Linux app window through WSLg | Save the `.slint` file. Live Preview reloads it when enabled. |
| RAM, idle or app selection rules | Fast headless tests in WSL 2 | Run the relevant test. After changing Rust code, rebuild and relaunch the affected program. |
| Chrome window switching, service or audio | Existing Debian VM in VirtualBox | Sync sources, build for Linux inside the VM and restart the changed process. Keep cached build artifacts. |
| Wake, HDMI, temperature or video performance | Laptop with the lid closed | Copy a compatible Linux binary to the running Debian system and restart that program. Reboot for startup tests or kernel changes. |
| Distribution contents or a clean boot from installation media | Fresh VM or test USB drive | Build and verify the image for a release or when testing a change to the image itself. |

[Slint Live Preview](https://docs.slint.dev/latest/docs/slint/guide/tooling/live-preview/) can stay connected to running Rust code. Renaming a property or event that Rust uses may require a rebuild. Enable the preview only during development. [Cargo](https://doc.rust-lang.org/cargo/reference/profiles.html#incremental) can reuse previous build results, so measure the initial build with dependencies separately.

### Testing RAM behavior without a separate simulator

**In WSL 2**, pass memory readings, time and a list of apps to the same function used in production. For example, pass 75.1% usage at 0, 29 and 30 seconds. This gives immediate results without waiting, exhausting memory or terminating processes. The menu can show actual WSL memory usage. Development tests must never automatically close processes on the host or in the development distribution.

**In VirtualBox**, use [Base Memory](https://docs.oracle.com/en/virtualization/virtualbox/7.2/user/working-with-vms.html) to limit RAM for the test Debian VM alone. For example, if you allocate 2 GiB and `MemTotal` is exactly 2 GiB, the countdown starts when `MemAvailable` falls below 512 MiB. Use the actual readings from the guest. Lowering the allocation alone may never trigger the threshold. Launch test apps under controlled conditions to verify the countdown and gradual closing of apps. A global [WSL 2 memory limit](https://learn.microsoft.com/en-us/windows/wsl/wsl-config) would affect other distributions too.

For everyday development, use `bash scripts/dev.sh`. To work on the UI separately, run the service and menu in two Linux terminals in VS Code. The first Live Preview build compiles additional dependencies.

```bash
cargo test -p tv-core memory
cargo run -p tv-service
SLINT_LIVE_PREVIEW=1 cargo run -p tv-ui --features slint/live-preview
```

### What to measure

- **Development time.** Measure the first build, a rebuild after one Rust change and the delay between saving a UI change and seeing it on screen. [Cargo build --timings](https://doc.rust-lang.org/cargo/commands/cargo-build.html#option-cargo-build---timings) reports compilation times per package. It excludes time spent waiting for the window to appear.
- **App response time.** Measure from command receipt through the state change to the visible result. Measure phone and local input separately. Record the median and worst times across repeated runs.
- **Laptop performance.** Measure memory, CPU, video frames, power draw and wake time on the target hardware using an optimized build with Live Preview disabled. The [measurement protocol](plan.md#measurement-protocol) defines timing for each scenario.

## Responsibilities

**MVC** separates the model, view and controller that handles input. **MVVM** places a view model between the view and model to prepare screen state and expose user actions. The menu uses a simple form of MVVM. Memory, sleep and process management belong outside the view model.

The [Cargo workspace](../Cargo.toml) also includes a Windows helper for phone pairing under WSL.

```text
Cargo.toml
crates/
  tv-core/                   shared rules and types in pure Rust
    src/memory.rs            decide which apps can close
    src/protocol.rs          local messages for memory readings and app commands
  tv-lan/                    Windows helper for the WSL phone remote
  tv-service/                Linux service for memory and app requests
    src/linux.rs             read /proc/meminfo
    src/apps.rs              launch allowed programs
    src/splash.rs            the logo on the screen until the menu's window is there
    src/main.rs              handle local connections
  tv-ui/                     app shown on the TV
    src/view_model.rs        screen state and actions independent of Slint types
    locales/*.json           strings by ID and language names
    src/i18n.rs              load translations and select a language
    src/preferences.rs       load and save PC TV preferences
    src/navigation.rs        what each key and focus ID does on every page
    src/panel.rs             the quick panel
    src/setup.rs, src/setup/ the steps of the first setup
    src/signin.rs            optional sign-in at start and after waking
    src/sleep.rs             the idle timer, standby and what holds it back
    src/display.rs           screen modes from xrandr, kept only after Keep, per screen
    src/power.rs             battery and temperature during sleep, in the system's journal
    src/power_button.rs      the laptop's power button, held back from systemd-logind
    src/wallpaper.rs         the wallpapers scaled once per size
    src/sound.rs             follow the picture with the sound and notice changes in PipeWire
    src/sound/               the outputs, the one to use, its volume and mute, and their list
    src/indicators.rs        volume and network, beside the clock and in the quick panel
    src/clicks.rs            the sounds that follow the focus
    src/chrome.rs            Chrome process, display capture and input
    src/remote.rs, src/remote/ the phone's page, pairing, taps and typing
    src/updates.rs, src/updates/ new versions, their notice and trial, and Debian's packages
    src/developer/           SSH, the terminal and the pctv command
    src/running.rs           apps left open with Home and the low memory warning
    src/apps/                My apps: Flatpak, the store page and the windows of apps under X11
    src/device.rs            resource usage and process list
    src/connectivity/        live network traffic, Wi-Fi and Bluetooth
    src/media/               files, photos and video playback
    src/main.rs              connect Slint to the service
    tests/                   integration tests that launch the built application
    ui/                      layout and styling in .slint files
    ui/scenes/               PNG backgrounds shared by Home and Settings, with SVG sources
vendor/
  tiny_http/                 the phone server's HTTP library, with limits on what it accepts
```

### Phone remote

The phone remote listens while pairing is open or a phone is paired. The UI serves a bundled page on the private IPv4 address shown in the QR code. A random four-digit PIN rotates every two minutes while pairing is open. Success or cancellation stops rotation. Five failed attempts require a manual reset. A valid PIN grants a browser session using an HttpOnly, SameSite=Strict cookie that lasts a year. The sessions are in `phones.json` in the configuration folder, which only the user can read, with the address and the kind of listener they were paired at. Another kind of listener or another fixed address ends them. Authenticated requests enqueue Slint input events.

In HTTPS mode TLS terminates in tv-ui and the session cookie has the Secure flag. Under WSL NAT, tv-lan relays encrypted traffic from the private LAN address on port 443 to WSL. The per-address certificate authority signs one server certificate, then its signing key is discarded.

The installed Debian image maps incoming HTTP on the private LAN address from port 80 to the unprivileged listener on 18084. The rule matches private IPv4 sources and local private destinations. The application also checks the interface subnet. Set `PC_TV_LAN_HTTP=0` in the installed session configuration to use HTTPS instead.

There avahi announces the machine's host name, and the listener accepts exactly `<host name>.local`, which is `pctv.local`, as the Host besides the address. The Origin has to match the Host in use, so any other name that a website points at the address (DNS rebinding) is refused. A cookie set at the name survives an address change within the same /24, because the browser sends it to the name. Such a phone gets no recovery data.

Under WSL, optional local HTTP shares port 80 with IIS via HTTP.sys. The helper serves only the `/pc-tv/` path. A single configured IP selects an address-specific reservation. A private /24 selects a weak wildcard reservation scoped to that path and restricts access to the current address on that subnet. It validates the interface, peer subnet and host. It then relays requests to the fixed WSL endpoint. The browser uses relative URLs. The session cookie is scoped to the corresponding path. HTTP provides no transport encryption.

The Rust listener and Windows helper check their own selected interfaces every two seconds. An address or mask change stops the old listener or relay. The UI clears the previous QR and PIN. While pairing is open or a phone is paired, it starts a replacement off the UI thread and retries failed starts after three seconds. The QR appears only after the new endpoint is ready. Leaving pairing prevents the retry loop from issuing another PIN.

For dynamic HTTP, an authenticated tab keeps a random lookup ID, one-time ticket and independent random proofs for each potential destination IP in memory. A move within the same private /24 invalidates the old session cookie. The old tab has five minutes to reconnect. After retrying the original address, a visible tab checks only the remote discovery path on that /24 with at most six simultaneous requests. Discovery sends the lookup ID without cookies, PIN or ticket. Only that phone’s original origin can read the proof for the current address. The tab verifies the address-specific proof and carries the ticket in a URL fragment, which the new page immediately clears. A same-origin POST redeems it for a fresh HttpOnly cookie and fresh recovery data. Revoking the phone invalidates recovery. So does a restart of PC TV before the phone has reconnected. HTTP does not protect against traffic interception on the LAN.

Touchpad input uses an authenticated WebSocket with origin checks. Each binary message contains a one-byte event kind and two signed 16-bit deltas in network byte order. A click has the moment it was made in place of the deltas. The phone merges movement while two updates are outstanding. The TV checks the session on each message and acknowledges it after Slint handles the event. The phone pairs each acknowledgment with its send timestamp in order. When idle, the open touchpad sends a five-byte probe through the same UI queue without generating input or resetting the sleep timer. The HTTP fallback measures requests to the remote, including an idle status request. The browser stores sensitivity per origin and applies it to one-finger motion before rounding. The ignored `phone_touchpad_lan` test uses Windows Node.js, Playwright and Chrome against an isolated WSL UI. It measures round trips through the UI thread, excluding screen presentation and physical Wi-Fi. Run it with the Windows helper path and HTTP configuration set while the normal app is stopped.

Arrows, OK, Back, Home and clicks are taps, which [taps.rs](../crates/tv-ui/src/remote/taps.rs) carries out one at a time, 100 ms apart. A tap more than 500 ms old is dropped, on the phone while it still waits there and otherwise on the TV when its turn comes. Neither side can measure that age alone, and their times of day differ. So the TV adds its own running milliseconds to its answers, and the phone keeps the difference to its own clock from the quickest recent round trip. It sends each tap with the moment it was made on the TV's clock. The age then includes the queue on the phone, the network and a busy menu, less the time that round trip took to reach the TV. It is never too high, so slow Wi-Fi alone does not drop every tap. A phone that slept meanwhile learns the difference anew. Without a known difference, as with a page opened before an update, the age counts from the arrival. Text and deletions carry no moment and are never dropped. The TV answers a tap once the menu has handled it, at the latest after 500 ms. After 250 ms without an answer the page dims its keys and shows that it is waiting. A dropped tap still counts as activity. The log then has a line with its age.

Live editing sends relative movements and text changes to `/live` in requests of at most 512 bytes. The menu tracks the last writer for the focused field. A different phone gets HTTP 409 and can confirm using the returned revision. No field contents are sent to the phone.

### Service protocol

The menu communicates with the service over a local Unix socket named `pc-tv-port.<uid>.v2` in Linux's abstract namespace. Named development sessions append the value of `PC_TV_INSTANCE` to the socket name. Each side checks the peer's user identity. See the [wire format and extension steps](extending.md#extend-the-service-protocol).

- Command 0 returns total and available RAM in KiB as two little-endian `u64` values. The menu polls once per second and reconnects automatically after a service restart.
- Command 5 returns the status of the four tiles. The service retains commands 1 and 6 for compatibility with external Chrome launches. The menu leaves these unused. Legacy commands 2 through 4 return an unavailable status.

### Local media and localization

The `tv-ui/src/media` module tracks folder history, selection and playback. The file browser and player share the same `MenuWindow`. Directory reads and image decoding run off the Slint thread. libmpv decodes video on the graphics chip that has the screen where it can (`hwdec`), and draws each frame in memory. At most one RGB frame waits for redraw. A worker thread copies, moves and deletes files. `media/transfer.rs` has the rules that keep them safe and knows nothing of the screen. `media/usb.rs` asks udisks2 to mount and eject USB drives, and [open-partition.sh](../image/open-partition.sh) to open partitions of the computer's own disks. That script runs as root, decides by itself which partition it opens, and only reads. Leaving the player closes the control channel. The worker releases the rendering context and then the player. Performance on the target laptop still needs measurement.

Slint retrieves strings through `Ui.t(id)`. A binding to the language index refreshes the open screen on a language change. Rust uses the same keys through `i18n::t`. Workers receive the language when an app opens or requests data. Storing the language code preserves the user's choice if the list order changes.

### Chrome integration

The `chrome` module runs standard Chrome with a dedicated profile on a private Xvfb display. RandR matches the PC TV window's physical pixel dimensions up to 4096 × 2304. While the user drags the window border, resolution changes at most once every 100 ms. Chrome redraws the page at the new size and XTEST uses the same dimensions for mouse coordinates. The virtual display number lies outside the usual range so its abstract socket cannot shadow WSLg display `:0`. Linux sends Xvfb SIGTERM if the parent crashes.

The active Chrome window's `_NET_WM_STATE_FULLSCREEN` messages control the visibility of the PC TV icon. Xvfb accepts local connections through an abstract Unix socket with a temporary authorization file. TCP is disabled. XTEST forwards input. When XDamage reports a change, the worker presents unobstructed fullscreen frames through a shared MIT-SHM segment on supported X11 hosts. Xvfb writes the frame and the host server reads it into a child of PC TV with an empty input region. Slint continues to handle input. This avoids the Rust channel swap and Slint upload during fullscreen playback, but still involves a server-side copy. Overlays, Wayland and unsupported X servers use the Slint frame path. There the worker wakes the UI thread for each frame and copies the next one only once the last was taken. Chrome fullscreen requests also switch the outer window to fullscreen.

The isolated [player script](../crates/tv-ui/src/chrome/player.js) reports only the visibility of fullscreen controls through the private DevTools pipe. A short timeout clears stale reports when a player frame is removed. Home pauses Chrome's dedicated process group with SIGSTOP and the worker stops capturing frames. Resuming or quitting first wakes the group with SIGCONT. Closing asks each Chrome window as its own close button would, so a page with unsaved text or a running download can object. Chrome then comes to the front in the menu, or waits behind another app until it is opened. A Chrome that is still there four seconds after the user chose Close may hang. The next Close then asks whether to force it, which ends its process group with SIGKILL. The memory guard never does. Frame transfer adds overhead, especially during video playback.

On the private display, PC TV intercepts `MapRequest` for Chrome windows with the role `browser` or `pop-up`. The first main window appears immediately. Each subsequent window waits for a decision in Slint. Further windows wait until it is made. A further tab that a page opens meanwhile is closed. Chrome DevTools pauses new pages. PC TV uses the `Browser.getWindowForTarget` response to distinguish a separate window from a tab. After the first page, a tab needs a decision if a page opened it: it has an opener or starts without an address. Tabs that PC TV opened itself, as for a favorite, blank ones and those that Chrome restores open at once. This check covers all sites without scanning DOM links. On denial, PC TV stops navigation, releases the original page and closes the specific tab by `targetId` or window by X11 ID. The prompt does not filter network traffic.

The `chrome/focus.rs` module uses inherited Chrome DevTools pipes to register the local `focus.js` script in an isolated context in each tab. It opens no network port. The script highlights the selected element and tracks the active suggestion. It draws the outline in a separate layer with the HTML Popover API to prevent clipping by the tab container. The layer passes input through and recalculates its position on scroll or layout changes. After Esc, the first vertical arrow key searches the page layout for a visible control above or below the search field. If none is available, Chrome handles Tab or Shift+Tab. The script leaves form field values unread.

### Apps from Flathub

The menu starts the apps of **My apps** itself, so `tv-service` and its protocol do not know them. `apps/flathub.rs` calls Debian's `flatpak` with `--user`. An app ID has to pass a strict check and goes to it as one argument, never through a shell. The output is read for the percentage and the errors for a reason. `apps/store.rs` holds the page and the one task that runs.

`apps/desk.rs` talks to the X server. The X-Resource extension names the process behind each window, because an app in a sandbox only knows its number in there. A window belongs to an app if that process descends from the one PC TV started. While an app is in front (`Ui.app-front`), PC TV grabs Home on the root window and sends the phone's keys and pointer through XTEST. Close sends `WM_DELETE_WINDOW`. `flatpak run --die-with-parent` ends an app with the menu, so that none stays open without a way back.

`apps/bar.rs` shows PC TV's button over an app in front. It is a second Slint window with X's override-redirect flag, so the window manager neither lists, focuses nor stacks it, and it lies above a full-screen window. While an app is in front, a timer asks X twice a second where the pointer is. The window gets the keyboard when its bar opens, and the app gets it back.

### Network and radio settings

The pages of **Settings → Connection** use separate workers for passive byte counters, hardware discovery, and the optional speed test. A one-second timer reads Linux interface counters while **Speed test** is open. The first reading and a route change start a fresh measurement interval. **Test network** explicitly starts the ping and bounded HTTPS transfers. The automated test exercises both directions on loopback with synthetic data.

On WSL a fixed PowerShell script accepts JSON on standard input and reads Windows adapters through NetAdapter and WinRT. It can submit a selected Wi-Fi network or start system Bluetooth pairing. Device IDs associate actions with the selected scan result. The host manages Ethernet settings and paired Bluetooth profiles. On Linux the UI sends requests to NetworkManager or BlueZ outside the UI thread. PC TV passes credentials through standard input and clears its password field on submit or cancellation. The operating system may save a connection profile.

### Power button

systemd-logind shuts the laptop down on a short press, and `image/system.sh` leaves that default alone. While the menu runs, `power_button.rs` holds a `handle-power-key` inhibitor lock through `systemd-inhibit`, which logind always honors, and receives the key through a grab on the X root window. So the press arrives whichever window has the focus. The lock hangs on a pipe that closes with the menu, also after a crash, and a menu that does not answer a press within twenty seconds loses it. A press then shuts the laptop down in order. A lock that was refused or whose process was killed is taken again within seconds. On the sign-in screen the question is `Ui.locked-power` in `signin.rs`, which covers that screen without opening a page.

### Developer tools

See [Developer mode](developer-mode.md) for the seven-press unlock, SSH, the terminal and the `pctv` command. The command sends menu changes over a separate per-user Unix socket. It does not expose a network listener.

### Sign-in

The optional [sign-in](usage.md#sign-in) lives in `signin.rs`. `Ui.locked` is the gate. While it is set, the handlers of `Ui.key` and `Ui.activate` pass everything to that module, and the phone, the `pctv` socket and the Chrome launcher turn requests away. menu.slint draws the screen over all pages instead of adding a page, so nothing that changes the page in the background can open the menu.

PAM's helper `unix_chkpwd` checks the password. pam_unix itself runs it for programs without root, and it only answers for the user who calls it. The password goes over a pipe, never into arguments, the environment, logs or files, and the buffers are overwritten afterwards. Exit code 0 opens, 7 is a wrong password, anything else opens nothing. Other PAM modules that an owner adds are not consulted. The choice is the file `sign-in` in the configuration folder, apart from the preferences, so that damaged ones cannot switch it off. The number of wrong passwords in a row is in `sign-in-failures`.

### Device metrics

The pages Device usage and Processes request samples only while visible. A worker reads `/proc`, disk usage for `/` and, when available, NVIDIA NVML, DRM's `gpu_busy_percent` or the time an Intel card has slept (RC6). CPU usage comes from the difference between samples relative to the total time across all cores. The RAM chart estimates app memory from `AnonPages` and kernel memory from the sum of `SUnreclaim`, `KernelStack` and `PageTables`. It groups the remaining used memory under Other and reads available memory from `MemAvailable`. Per-process RSS can count shared pages more than once.

### Session and crash recovery

`image/session.sh` starts one `tv-service` for the session and keeps it when the menu crashes. A menu that ends with an error starts again in the same X session after a short wait. After five crashes, each within ten minutes of its start, `image/stopped.py` offers another try, a restart and, unless the menu asks for a password at its start, a terminal instead. This count is separate from the three quick boots after which `display.rs` gives up a remembered screen mode, because menu restarts within a boot are not boots. A menu that ends well, as with `pctv restart`, ends the session, and automatic login starts a new one.

### Example of how the RAM policy divides responsibilities

| Example | Responsibility |
|---|---|
| Linux reports 81% usage and app activity times | The service reads memory. The menu knows its apps and passes both to the rules. |
| Usage above 75%, candidate selection and a 30-second deadline | The library decides based on the supplied data and time. The menu starts the apps, so none is left to close after it restarts and the deadline goes with it. |
| “Chrome will close in 12 seconds,” the app list and available actions | `running.rs` prepares the screen data. |
| Size, color and highlighting of the Cancel button | Slint displays state and forwards the press. `running.rs` handles cancellation. |

## Cost of changing technologies

| Change | What stays | What to adapt and retest |
|---|---|---|
| Replace Slint with another UI library | Service, rules, messages and the Slint-independent view model | Rewrite visual components, action bindings, focus handling and any animations. |
| Change Wayland compositors | Usually the UI and most of the service | Session startup, shortcuts, window activation and closing, phone input forwarding and returning from Chrome. |
| Switch from Wayland to X11 | Rules and probably most of the Slint UI | Adapt window management, input, displays and app integration. Repeat full session tests. |

[Wayland](https://wayland.freedesktop.org/architecture.html) is a protocol. The compositor manages how windows appear and receive input. [Slint through Winit](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/) supports Windows, Wayland and X11. This makes the menu easier to port. Controlling other apps' windows requires a separate test.

**Check the separation.** Rule tests must pass without Slint or a graphical session. Changing the RAM threshold must never require editing a layout file. Changing the UI must never require rebuilding the service.

## Evidence behind the design

| Study | Findings and limitations | Implication for PC TV |
|---|---|---|
| [Parnas, 1972, Communications of the ACM](https://doi.org/10.1145/361598.361623) | Compares two ways of dividing a sample program and argues for hiding decisions likely to change. This is a design argument. | Isolate dependencies on Slint and the window manager in specific modules. |
| [Kouroshfar et al., 2015, MSR](https://seal.ics.uci.edu/publications/2015MSR.pdf) | In the project histories studied, changes spanning modules correlated more strongly with defects than changes within a module. Correlation alone cannot establish cause. | Watch for simple changes that routinely require edits across many components. |
| [Verdecchia, Malavolta and Lago, 2019, IEEE ICSA](https://doi.org/10.1109/ICSA.2019.00023) | Synthesizes research and experience with Android app architecture, including guidance on separating presentation from state management. | Give the service ownership of state and make screen preparation easy to test. |
| [Wilson, Wedyan and Omari, 2022, IEEE IDSTA](https://doi.org/10.1109/IDSTA55301.2022.9923083) | MVVM scored better on some metrics, including test coverage, in a small C# example. One example and four tests per variant cannot support general conclusions about Rust. | Validate MVVM with a real menu change and a headless test. |

The three packages used on the TV correspond to the two installed programs and their shared rules. The Windows helper is only needed during development.
