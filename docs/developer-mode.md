# Developer mode

Open **Settings → Updates → About this device**. Select **Linux kernel** and press OK seven times, or click the row seven times. A countdown shows how many presses remain. Activating a different row or reopening About resets the count.

The seventh press adds **Developer** at the end of the list in Settings, a button for it in **Settings → Updates** and an SSH switch in **Settings → Security**. The focus stays on the row, so one press too many changes nothing. Go Back to reach the button. The unlock survives restarts. It leaves SSH off on a normal installation. The Developer section holds the terminal and the frame rate switch. An explicit `PC_TV_FPS=1` still turns on the counter at startup.

## Use the terminal

Choose **Open terminal** for a full-screen Bash shell as the TV user. Use a physical keyboard or click keys on the screen. **⇧** switches letter case. F12 hides or restores the on-screen keyboard. **Home**, also on a paired phone, closes the shell and returns to the TV menu. The phone's other keys, text and touchpad do nothing while the terminal is open. Finish any work you want to keep before leaving.

The installer includes GTK and VTE for the terminal. For a development checkout on Ubuntu, install `python3-gi gir1.2-gtk-3.0 gir1.2-vte-2.91` and start the regular menu. The design preview omits the developer tools.

## Connect over SSH

1. Set a personal password under **Settings → Security → Password**. While the TV account uses the default password, or the helper cannot verify that it has changed, the SSH switch does not turn SSH on. It opens this view instead.
2. On the installed Debian system, enable **SSH access** under the password. The first activation downloads OpenSSH Server if needed. Wait for the switch to show its actual state.
3. On another computer, use the displayed command, for example `ssh tv@192.168.1.25`. Choose the address of the TV interface on your network. Reopen Security after changing networks to refresh the addresses.
4. Turn **SSH access** off when finished. This stops and disables the SSH service and socket. It leaves the package installed.

The server accepts only the user `tv`, and only from the private IPv4 networks 10.0.0.0/8, 172.16.0.0/12 and 192.168.0.0/16. Turning the switch on writes these rules to `/etc/ssh/sshd_config.d/00-pctv.conf`, which Debian reads before its own settings. The addresses shown are the private IPv4 addresses of this device.

If SSH cannot start, the helper turns it off again, so it does not come up after a restart. Only the installed image provides the root-owned helper and sudo rules for this switch. A laptop installed before that gets both with the system part of an update.

## Control the menu with pctv

Use `pctv help` in the terminal or an SSH login as `tv`. Each command below runs independently.

```sh
pctv favorite add "Library" https://example.org/
pctv favorite remove "Library"
pctv app add "Calculator" /usr/bin/gnome-calculator
pctv app remove "Calculator"
pctv set text-size 2
pctv set sleep 1800
pctv screenshot > screen.png
pctv key down down ok
pctv logs
pctv updates
pctv restart
```

- **Favorites** use an HTTP or HTTPS address and an unused name. A new favorite fills the first free Home slot. If Home is full, find it under **All sites**. Finish editing favorites and leave All sites before using these commands.
- **Apps** appear as launchers under **Home → My apps**. Supply the absolute path of an installed executable. The example requires GNOME Calculator. Reusing an app name replaces its launcher. The command accepts no shell expression or arguments. Removing a launcher keeps the app installed.
- **Names** can contain up to 32 characters. Quote names containing spaces.
- **Settings** apply immediately and are saved like menu changes.
- **Screenshot** writes a PNG of the whole screen to standard output, whichever program is in front. From another computer, run `ssh tv@192.168.1.25 pctv screenshot > screen.png`. Windows PowerShell damages such files, so run the command in Command Prompt or Git Bash there.
- **Key** presses keys in the focused window: `up`, `down`, `left`, `right`, `ok`, `back`, `home`, `delete` or single characters that the laptop's keyboard layout has. An unknown name presses none of them.
- **Logs** prints the last 100 lines of the installed session’s `~/tv-ui.log`, which goes on after a crash of the menu.
- **Updates** compares the installed package version with the latest release tag, including prereleases. It leaves installation to the user.
- **Until someone has signed in** on the TV, when [sign-in](usage.md#sign-in) is on, the menu refuses every command except `logs` and `updates`, which do not need it.
- **Restart** exits the menu. The installed system starts a fresh TV session through automatic console login. A standalone development session simply exits.

| Setting | Accepted values |
|---|---|
| `wallpaper` | 0 Hills at night, 1 Sea, 2 Forest, 3 No image |
| `accent` | 0 Apricot, 1 Blue, 2 Green, 3 Yellow |
| `text-size` | 0 Small, 1 Normal, 2 Large |
| `sleep` | 0 Never, 1–86399 seconds |
| `fps` | 0 off, 1 on |

The menu receives changes on a Linux abstract Unix socket and checks that the caller has the same user ID. In a source checkout, use `cargo run --locked -p tv-ui -- --pctv help` in a second terminal. For a named development session, set the same `PC_TV_INSTANCE` on both commands. The packaged `pctv` wrapper and SSH controls require the updated installer files.
