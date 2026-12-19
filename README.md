<h1 align="center"><img src="docs/images/pc-tv.svg" width="186" alt="PC TV"></h1>

<p align="center">
  <a href="https://github.com/HackingCZE/PC_TV_port/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/HackingCZE/PC_TV_port?color=7cdab3"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-7cdab3"></a>
  <a href="https://slint.dev"><img alt="Made with Slint" src="https://img.shields.io/badge/made_with-Slint-7cdab3"></a>
</p>

**Turn an older laptop into a TV box.** Connect it to your TV over HDMI. PC TV boots straight into a Debian 13 menu you can control with arrow keys, a mouse or your phone.

| Home | First setup | Chrome |
|:---:|:---:|:---:|
| [![Home with four apps and favorite websites](docs/images/home.png)](docs/images/home.png) | [![Choosing the menu language](docs/images/setup.png)](docs/images/setup.png) | [![TV toolbar over a new Chrome tab](docs/images/chrome.png)](docs/images/chrome.png) |

## What you can do

- Open favorite sites from Home, browse Chrome with the TV toolbar and return to your tabs later.
- Play local videos, start a photo slideshow or browse files on mounted drives.
- Pair a phone by QR code and PIN for a touchpad, arrow keys and text entry.
- Choose from 11 languages or [import your own translation](docs/languages.md). Adjust text size, background and sleep timer.

Closed-lid operation, wake and TV remote support still need [hardware testing](docs/plan.md#why-start-with-the-tv).

## Install

> [!WARNING]
> The installer erases the entire disk you choose. Dual boot is unsupported. Back up your files first. Writing the USB stick also erases it.

Use an amd64 PC with a spare disk (16 GB or more), ideally 8 GB of RAM, a 2 GB or larger USB stick and internet access during installation. A wired connection is easiest.

1. Download `pc-tv-<version>.iso` from the [latest release](https://github.com/HackingCZE/PC_TV_port/releases/latest).
2. Write it to the USB stick with [balenaEtcher](https://etcher.balena.io/) or [Rufus](https://rufus.ie/) in DD mode.
3. Boot from USB, choose **Install PC TV** and select the disk to erase. Allow about 15–30 minutes for installation.
4. After restart, follow the setup screens. Change the default password (`tv` / `pctv`) during setup or later in **Settings → Power → Password**.

## Guides

[Using PC TV](docs/usage.md) · [Development and releases](docs/development.md) · [Extending PC TV](docs/extending.md) · [Contributing](CONTRIBUTING.md)

[Architecture](docs/architecture.md) · [Requirements and decisions](docs/requirements.md) · [Project plan](docs/plan.md)

## License

PC TV uses the [MIT License](LICENSE), [Slint](https://slint.dev) under its Royalty-free Desktop, Mobile, and Web Applications License, and [Inter](crates/tv-ui/ui/fonts/OFL.txt) under the OFL. See the [intro sound credits](tools/intro/CREDITS.md). Debian and Google Chrome have their own licenses.
