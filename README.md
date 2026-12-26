<h1 align="center"><img src="docs/images/pc-tv.svg" width="186" alt="PC TV"></h1>

<p align="center">
  <a href="https://github.com/HackingCZE/PC_TV_port/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/HackingCZE/PC_TV_port?color=7cdab3"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-7cdab3"></a>
</p>

<p align="center">
  <a href="https://slint.dev"><img alt="Made with Slint" src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" width="160"></a>
</p>

**Turn an older laptop into a TV box.** Connect it to your TV over HDMI. PC TV boots straight into a Debian 13 menu you can control with arrow keys, a mouse or your phone.

| Home | First setup | Chrome |
|:---:|:---:|:---:|
| [![Home with four apps and favorite websites](docs/images/home.png)](docs/images/home.png) | [![Choosing the menu language](docs/images/setup.png)](docs/images/setup.png) | [![TV toolbar over a new Chrome tab](docs/images/chrome.png)](docs/images/chrome.png) |

## What you can do

- Open favorite sites from Home, browse Chrome with the TV toolbar and return to your tabs later.
- Play local videos and photo slideshows. Copy, move and delete files, also on USB drives. Open the files of Windows on the same computer, [read only](docs/usage.md#local-media).
- Pair a phone by QR code and PIN for a touchpad, arrow keys and text entry.
- Install a few free apps, such as VLC, Kodi or RetroArch, from [Flathub](https://flathub.org) and [leave them with Home](docs/usage.md#my-apps). They are made by others and PC TV does not test them.
- Let the picture and the sound follow the HDMI cable, or choose the screen, the resolution and the sound output in Settings.
- Choose from 11 languages or [import your own translation](docs/languages.md). Adjust text size, background and sleep timer.
- Get a notice when a new version is out, and update Debian and Chrome with a button. Nothing is installed until you confirm it.
- Ask for a password at start if you like. [Sign-in](docs/usage.md#sign-in) is off by default.

Version 0.3 was tried on one laptop and in a virtual machine. Closed-lid operation and some ways to wake it still need [testing on real hardware](docs/testing-0.3.md). TV remotes that work through HDMI-CEC are [not supported yet](docs/plan.md#why-start-with-the-tv).

## Install

> [!WARNING]
> Back up everything on the laptop first. A wrong choice when partitioning erases data, and shrinking a partition can fail. Writing the USB stick erases it.

You need a 64-bit (amd64) laptop or PC with at least 16 GB of disk space, ideally 8 GB of RAM, and a USB stick of 2 GB or more. The installation needs no internet connection. Only Google Chrome is downloaded, by the installer over a network cable or later by the setup.

1. Download `pc-tv-<version>.iso` from [Releases](https://github.com/HackingCZE/PC_TV_port/releases). These steps are for version 0.2 and later. Version 0.1.0 can only erase a whole disk.
2. Write it to the USB stick with [balenaEtcher](https://etcher.balena.io/) or with [Rufus](https://rufus.ie/) in either of its modes.
3. Start the laptop from the stick and choose **Install PC TV**. Install into free space, for example [next to Windows](docs/usage.md#next-to-windows), or on a whole disk. The installer lists the changes and asks before it erases anything. Then it takes 10–30 minutes.
4. After the restart, follow the setup screens. Change the default password (`tv` / `pctv`) there or later in **Settings → System → Security → Password**.

[Installation in detail](docs/usage.md#install) covers the boot menu keys, every partitioning choice, other systems on the disk and [removing PC TV again](docs/usage.md#remove-pc-tv-again).

## Guides

[Using PC TV](docs/usage.md) · [Development and releases](docs/development.md) · [Extending PC TV](docs/extending.md) · [Contributing](CONTRIBUTING.md)

[Developer mode](docs/developer-mode.md) · [Translations](docs/languages.md) · [Architecture](docs/architecture.md) · [Requirements and decisions](docs/requirements.md) · [Project plan](docs/plan.md)

## License

PC TV uses the [MIT License](LICENSE), [Slint](https://slint.dev) under its Royalty-free Desktop, Mobile, and Web Applications License, and [Inter](crates/tv-ui/ui/fonts/OFL.txt) under the OFL. See the [intro sound credits](tools/intro/CREDITS.md). Debian's packages, which the image carries, and Google Chrome, which is downloaded, have their own licenses.
