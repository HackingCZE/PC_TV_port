# Development

[Using PC TV](usage.md) · [Extending PC TV](extending.md) · [Developer mode and pctv](developer-mode.md) · [Translations](languages.md) · [Contributing](../CONTRIBUTING.md) · [Release process](#prepare-a-release)

Run the commands below from the repository root in Linux. The menu and service use Linux APIs. On Windows, use Ubuntu 24.04 in WSL 2 with WSLg and the VS Code WSL extension.

## Ubuntu setup

On Windows, install VS Code and its [WSL extension](https://code.visualstudio.com/docs/remote/wsl). In PowerShell, run `wsl --list --verbose` to check that Ubuntu uses version 2. If you need a new distribution, run `wsl --install -d Ubuntu-24.04` from an administrator PowerShell, restart if prompted and open Ubuntu to create your Linux user.

Install stable [Rust via rustup](https://rustup.rs/) inside Ubuntu. If you need a checkout, run `git clone https://github.com/HackingCZE/PC_TV_port.git` and open the `PC_TV_port` directory. Install the build and runtime dependencies in Ubuntu.

```bash
sudo apt update
sudo apt install build-essential pkg-config libssl-dev libxkbcommon-dev libxkbcommon-x11-0 libfontconfig1-dev libwayland-dev fonts-dejavu-core xvfb xauth curl iputils-ping
sudo apt install --no-install-recommends libmpv-dev
rustup component add clippy rustfmt
```

Install [Google Chrome for Linux](https://www.google.com/chrome/) separately using its Ubuntu or Debian DEB package. The menu reports missing apps when you try to launch them. Xvfb hosts Chrome inside the TV window. Native Linux network controls also need NetworkManager and BlueZ running.

For Chinese, Arabic, Urdu, Hindi and Bengali text, install `fonts-noto-cjk` and `fonts-noto-core`. The installer image carries both packages.

## Run in VS Code and WSL 2

In Ubuntu with WSLg, open the project folder with `code .` or run **WSL: Reopen Folder in WSL** in VS Code. Check that the lower-left corner shows **WSL: Ubuntu**. Install the recommended [extensions](../.vscode/extensions.json) for Rust and Slint.

1. Press **Ctrl+Shift+B** to build the project and run the service and menu. Closing the window also stops the service started by this task.
2. Run **Tasks: Run Test Task** to test the entire workspace.

Under WSLg the menu uses XWayland, because Weston can crash when you move or resize windows. The same build supports Wayland, but the installed session runs on X11. Device metrics describe the Linux environment. Windows manages the physical Wi-Fi and Bluetooth adapters.

## Run from a terminal

From the project root, run the workspace tests and start the service and menu.

```bash
export CARGO_TARGET_DIR="$HOME/.cache/pc-tv-port/target"
cargo test --workspace --locked
bash scripts/dev.sh
```

The script builds the Linux programs, starts the service and stops that service when the window closes. Build artifacts go into the Linux cache, so the project can stay on the Windows drive. On WSL it also tries to build the Windows LAN helper. If the helper is unavailable, you can still work on the menu.

Use `PC_TV_INSTANCE=settings-alpha bash scripts/dev.sh` to run a second copy with its own build cache, profile, settings, service socket and window title.

A fresh profile starts with the setup wizard. Run `PC_TV_INTRO=0 PC_TV_SETUP=0 bash scripts/dev.sh` to go straight to Home for one run. Set `PC_TV_FPS=0` to hide the development frame counter. See [Using PC TV](usage.md) for navigation and keyboard shortcuts.

## Developer tools

In the running menu, open **Settings → System → About this device** and activate **Linux kernel** seven times. The [developer guide](developer-mode.md) covers the terminal, SSH setup and every `pctv` command. The unlock also reveals the frame rate switch and, in **Security**, SSH.

## Design preview

In VS Code, choose **Tasks: Run Task → PC TV: náhled designu** (design preview) or run `cargo run --locked -p tv-ui -- --design`. The preview uses sample data and shows app mockups when you select tiles. It skips the service and external apps and does not save websites. Press F5 for the RAM warning, F6 for sleep, F7 for shutdown, F8 for five phone screens (use the arrow keys to switch), F9 for pairing and F10 for My apps.

Appearance changes in preview last until you close the menu. System settings, the preview player, preview file operations, phone controls, the QR code, PIN and countdowns are visual prototypes. They leave the laptop's audio, network and power settings unchanged.

Slint loads shared components from [widgets.slint](../crates/tv-ui/ui/widgets.slint) and colors and state from [state.slint](../crates/tv-ui/ui/state.slint). [menu.slint](../crates/tv-ui/ui/menu.slint) arranges the pages on a 16∶9 canvas. Live Chrome fills the window and redraws at the new resolution on resize. The UI combines icons from the supplied design with [original landscape scenes](../crates/tv-ui/ui/scenes). [Inter](https://github.com/google/fonts/tree/main/ofl/inter) uses the [OFL license](../crates/tv-ui/ui/fonts/OFL.txt). To capture screenshots in `target/`, run `cargo test --locked -p tv-ui render_design -- --ignored` under WSLg.

## Tests

The workspace command above runs the default suite. GitHub runs it for every pull request and release branch, with a syntax check of the shell scripts. It builds the update package and the image only for a version tag. Use `cargo test --locked -p tv-core` for headless rules and protocol tests. The following graphical checks are opt-in. See [Contributing](../CONTRIBUTING.md#testing) for which environment to use.

### Appearance

The [integration test](../crates/tv-ui/tests/appearance.rs) selects a background with the arrow keys, restarts PC TV and compares the rendered result. It uses a temporary profile and private display. Install `xvfb` and `xauth` in Linux first.

```bash
cargo test --locked -p tv-ui --test appearance -- --ignored
```

For visual checks under WSLg, run `cargo test --locked -p tv-ui --bin tv-ui render_preferences -- --ignored`. It saves large-text previews of the settings, backgrounds and media clocks in `target/`.

### Local media

The **PC TV: testovací média** (test media) task uses the local `target/test-media` directory. To repeat the graphical test, save the [MDN clip](https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.mp4) as `Videos/Květina.mp4` and [three photos from scikit-image](https://github.com/scikit-image/scikit-image/tree/v0.24.0/skimage/data) in `Pictures` under that directory. Git excludes these files.

```bash
PC_TV_MEDIA_ROOT="$PWD/target/test-media" cargo test --locked -p tv-ui play_local_media_in_one_window -- --ignored
```

### Phone page

`node crates/tv-ui/tests/phone-taps.cjs` checks how the phone page times and orders taps. It needs only Node.js. GitHub does not run it.

## Phone remote in WSL

Start with `bash scripts/dev.sh --pair-phone`. Follow the [pairing steps](usage.md#pair-a-phone) after configuring the connection below.

WSL NAT requires Windows Rust with MSVC and the Windows SDK. The script makes no firewall or URL reservation changes. `PC_TV_PHONE_PORT` controls the internal WSL listener. Native development outside the installed image defaults to HTTPS on 8443. A phone stays paired across restarts. With HTTPS or a fixed address that ends when the address or the port changes.

**HTTPS** is the default when there is no `phone-http-ip` file. Transfer the public `pc-tv-root.crt` from the PC to your phone over a trusted channel and enable trust for it. WSL development exports it to `target/pc-tv-root.crt`. Never transfer `phone-identity.pem`. If the LAN IP changes, remove the old trust and repeat with the new certificate. The default WSL address is `https://<LAN-IP>/`. Allow only the helper on TCP 443 from your trusted local subnet for this mode.

**Optional HTTP.** Local HTTP shares port 80 with IIS. Open `http://<LAN-IP>/pc-tv/` or scan the QR. The Windows HTTP service must already be reachable on your trusted LAN. HTTP leaves pairing and control traffic unencrypted.

For automatic DHCP updates within one trusted private /24, reserve `http://*:80/pc-tv/` once for the Windows user via [HTTP.sys URL ACL](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/netsh-http). This [weak wildcard](https://learn.microsoft.com/en-us/windows/win32/http/routing-incoming-requests) covers the path across host addresses. Check for conflicts and remove any superseded PC TV reservation for the specific IP. Put the subnet alone, for example `192.168.1.0/24`, in `$XDG_CONFIG_HOME/pc-tv-port/phone-http-ip` inside WSL. For named development instances the config directory is `$HOME/.cache/pc-tv-<instance>/config/pc-tv-port`. Restart once. The helper checks the destination IP, Host header and client subnet. A different subnet needs explicit configuration.

For a fixed address, keep the exact IP in that file and reserve only `http://<LAN-IP>:80/pc-tv/`. Remove the file and restart to return to HTTPS.

## Build the installer image

`scripts/build-iso.sh` builds `target/pc-tv.iso`. The image is the Debian 13 network installer with PC TV, its packages and the installer's answers added. It installs a system that boots straight into the menu.

```bash
sudo apt install xorriso apt-utils wget   # once
bash scripts/build-iso.sh
```

Run the script in the same Ubuntu environment as the development build. The first run downloads the Debian installer, about 800 MB, and keeps it in `~/.cache/pc-tv-port/iso`. Every run also downloads the packages of [packages.txt](../image/packages.txt) with all their dependencies and puts them on the image, so that the installation needs no network. The image of 0.2.4 is 1.3 GB. The packages added since then, such as Flatpak and the drivers for video decoding, make it larger. By how much is not measured yet.

The image starts with **Install PC TV**, which asks for the language, the country and the keyboard layout, and then how to partition: into free space next to another system, on a whole disk, or manually. It erases nothing before you confirm the changes. [room.sh](../image/room.sh) explains how to make room when no disk has 16 GB free.

For the test bench, `PC_TV_BENCH=1 bash scripts/build-iso.sh` adds an SSH server, the files in `target/test-media` as sample videos and photos, and the **Automatic install** entry, which erases the first disk without asking. Use that image only in a virtual machine with a blank disk.

With a connection the installation also downloads Google Chrome, and without one the setup offers Chrome later. The installed system has one account, `tv` with the password `pctv`, which the first-run setup offers to change. The answers are in [preseed.cfg](../image/preseed.cfg), the steps after the installation in [install.sh](../image/install.sh) and the session in [session.sh](../image/session.sh).

The time zone follows the country chosen in the installer. The setup and **Settings → Look and language → Date and time** change it with `timedatectl`, which [system.sh](../image/system.sh) allows the TV user.

To install in VirtualBox, attach the image to a machine with a blank disk and one processor core. The Debian installer hangs at 13% with two cores. Raise the count after the installation.

## Prepare a release

A pushed tag `v<version>` makes GitHub test, build and publish a test release, see [build.yml](../.github/workflows/build.yml).

1. Run `bash scripts/release.sh <version>` on the release branch. It sets the version in [Cargo.toml](../Cargo.toml) and `Cargo.lock`, starts `docs/releases/<version>.md` from the commits since the last tag and stops. If that file is already there, as the draft for 0.3.0 is, it goes on with step 3.
2. Edit that file, such as [0.2.4.md](releases/0.2.4.md). The workflow uses it as the release notes. The notice on the TV shows the first sentence of the first six items in its first list.
3. Run the script again if it stopped. It runs the tests and builds the update package and [the image](#build-the-installer-image) with their checksums into `target`. Install the image in a VM, on a blank disk and into free space next to another system, with the network off. Check that the installer offers no automatic install entry. Detach the ISO and confirm the installed system boots into setup and then Home.
4. Type the tag where the script asks for it. Only then does it commit the version, tag the commit and push both. Anything else stops it, and it can be run again. **Check for updates** finds a tag as soon as it is pushed, so confirm only when ready. The notice on the TV waits for step 6.
5. The workflow checks that the tag and `Cargo.toml` name the same version. It runs the tests and builds the update package and the ISO at the same time, and publishes them with their checksums and `update.sh` as a prerelease when both have passed. A TV can install the version only from then on.
6. Try the update and the ISO from the release. To make it the latest stable release, remove the prerelease mark in [GitHub Releases](https://github.com/HackingCZE/PC_TV_port/releases). Only then does the notice on every TV offer it, and never a tag such as `v0.3.0-rc.1`.

`bash scripts/package.sh` builds the two files that **Settings → System → Updates** needs on a release: `target/pc-tv-<version>-amd64.tar.gz` with `tv-ui`, `tv-service` and the system part, and its `.sha256`. Build them by hand only to test.

## Test an update

`bash scripts/update.sh v<version>` does by hand what the button in Settings does. It downloads the package of a published release, compares the checksum, starts `tv-ui --version` once and stages both programs for the next TV session. Your checkout and the running session stay as they are. It needs no Rust tools. `PC_TV_RELEASES` points it at another address with the same layout, `<address>/v<version>/pc-tv-<version>-amd64.tar.gz`.

Before the new version is used, the script runs `sudo /opt/pctv/update-system.sh <version>`. The session user may do that without a password, so it takes nothing but a version, downloads that release from GitHub itself and never goes back to an older one. It then runs [system.sh](../image/system.sh) from the package, the same script as the installer, as root. With `PC_TV_RELEASES` set this step is left out.

The script also puts the new version on trial. It writes its folder, the number of starts and the folder of the version before into `~/.local/share/pc-tv-port/trial`. [session.sh](../image/session.sh) counts each start there, and the menu removes the file after half a minute. After three starts the next one goes back to the version before and leaves the name of the failed one in `failed`. To try this on a test system, install a version whose `tv-ui` prints the right `--version` and otherwise exits.

[update-debian.sh](../image/update-debian.sh) updates Debian's packages and Chrome for **Debian and Chrome** in **Settings → System → Updates**. By hand, run `sudo /opt/pctv/update-debian.sh check` and then the same with `install`. The tests run it with stand-ins for apt and dpkg.

- Put everything that root owns into `system.sh`, so that it can run again at any time.
- Add Debian packages to [packages.txt](../image/packages.txt) and firmware to [firmware.txt](../image/firmware.txt). Installation and update both check that all of them are there.

On a system installed before 0.2.2, `sudo ~/.local/share/pc-tv-port/current/tv-ui --system` does this step the first time.
