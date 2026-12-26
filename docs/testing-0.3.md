# Testing 0.3

**Everything new in 0.3 is untested on real hardware.** GitHub only ran automated tests, without a screen, a TV, a phone or a sound card. These parts have never run for real at all:

- the installer image with its new packages
- file operations on a real USB drive, and Eject
- the choice of the sound output, and Bluetooth
- installing and starting apps from Flathub
- The updates of **Debian and Chrome** on Debian 13
- the lock on the laptop's power button
- the screen after five crashes of the menu
- the way back from a version that does not start, on an installed system

Start with VirtualBox, where a mistake costs nothing. Go on to the laptop when points 1 to 5 pass. Back it up first. Tick what works. For what does not, write down the number, what you saw and the last lines of `pctv logs`. The numbers in brackets are pull requests or issues on GitHub.

**Prepare**

- Build the image in Ubuntu with `bash scripts/build-iso.sh`, see [Development](development.md#build-the-installer-image).
- In VirtualBox use 4 GB of RAM, a disk of 30 GB and the sound card AC97. Install with one processor core, then use two.
- Type the commands below in **Settings → System → Developer → Open terminal**, or over SSH where it says so. [Developer mode](developer-mode.md) says how to unlock both. SSH needs your own password.

## The 12 most important

### In VirtualBox

- [ ] **1. Build the image.** It ends without an error and shows the size of `target/pc-tv.iso`. Write the size down. (#53, #58, #62)
- [ ] **2. Install on a blank disk with the network off, then detach the ISO.** It asks for no network. The setup starts, and after it Home. (#1)
- [ ] **3. Install into free space next to another system.** The boot menu shows both for 5 seconds. Both start, and the files of the other one are still there. (#1)
- [ ] **4. Copy, move, replace and delete a folder of test files, and cancel one copy.** Every file is where it belongs and opens. After Cancel the original is whole and no half copy is left. (#54)
- [ ] **5. Over SSH, run `pkill -SEGV tv-ui` once, then again each time the menu is back, five times in all.** The menu comes back by itself. After the fifth time a small screen offers **Try again**, **Restart the computer** and **Terminal**, and each works. (#50)

### On the laptop with the TV

- [ ] **6. Install from the USB stick next to Windows, with Secure Boot on.** The stick starts. Afterwards PC TV and Windows both start, and the files in Windows are there. (#1)
- [ ] **7. Close the lid. Unplug the HDMI cable, plug it in again.** The menu is on the TV and the laptop's screen is off. Without the cable, picture and sound go to the laptop, and with it back to the TV. The open app stays open. (#27, #39)
- [ ] **8. Choose Sleep. Wake it with the phone, the mouse, a key and by turning the TV on, one after another.** Each brings the picture back to where you were. If only the TV does not, note its model. (#11)
- [ ] **9. Press the power button briefly: asleep, in the menu, over a video and over Chrome in full screen.** Asleep it only wakes. Otherwise the **Power** question appears. The laptop never turns off by itself. (#56)
- [ ] **10. Leave it idle overnight on the charger with the lid closed.** In the morning it is still running, and the phone wakes it. If it is off, follow [these steps](usage.md#if-the-laptop-turned-itself-off). (#36, #48)
- [ ] **11. Set sleep to one minute and play the video that showed the countdown.** No countdown while it plays. One minute after a pause the TV sleeps. Try YouTube and a video embedded in another site too. (#34, #37)
- [ ] **12. When a test version is published, update a system with 0.2.4, first in VirtualBox.** The new version starts after the restart. Settings, favorites and paired phones are still there. (#46)

## More in VirtualBox

### Installer and setup

- [ ] **13. Install on a full disk, in English, Czech and Arabic.** A message explains how to make room. Both answers do what they say, and nothing is cut off. (#38)
- [ ] **14. In the setup, search for "Prague" in the time zone step, and pick another city from the list.** The clock changes at once, and the zone is still set after a restart. (#43)
- [ ] **15. In Settings → Picture and sound → Screen keep a mode smaller than Full HD. Then turn the machine off and on three times, each within three minutes of the last start.** The menu asks whether to switch for good and names the size really in use, not Full HD. (#44)

### Settings and texts

- [ ] **16. Go through every page of Settings with the arrows, the mouse wheel and the phone. Then choose the other look in Look and language → Layout of Settings and do it again.** Every control can be reached, and Back goes up one page. With the menu on the left, Left from the first column and Up from the first row lead to the menu. In both looks a click beside the quick panel closes it. (#63)
- [ ] **17. Look at Home, the quick panel, all of Settings, Files, My apps and Updates with large text, then in Arabic and Russian.** Nothing is cut off or covers something else. (#42, #57, #59, #60, #63)
- [ ] **18. Hold the left mouse button on a site, let go and click another place. Hold the right one to edit it. Then click the right one briefly.** The site moves, the form opens, and the short click goes back. (#61)
- [ ] **19. Set `RES=1366x768` in `~/pctv.env` and restart.** The wallpaper is smooth and no line is left at the right edge. Empty `RES=` again afterwards. (#47)

### Sign-in

- [ ] **20. Set your own password, then turn on Sign in at start and after waking. Restart.** Only the password screen shows. The right password opens the menu. After the third wrong one it waits 5 seconds. (#49)
- [ ] **21. Choose Sleep while a video, Chrome in full screen or a copy is open, and wake it.** The password comes first and nothing shows behind it. Then the video is paused, the tabs are there and the copy went on. (#49, #55)
- [ ] **22. Try the [way back](usage.md#sign-in) with Ctrl+Alt+F2.** After the restart the menu opens without a password. (#49)

### Apps, memory and updates

- [ ] **23. Go Home from a playing video, a slideshow and a folder in Files, and return.** Each is where you left it, and the video is paused. **Running apps** lists all three. (#50)
- [ ] **24. Give the machine 2 GB of RAM. Open Chrome with several tabs, a video and Files.** A warning lists the apps in the background and counts down 30 seconds. **Keep all open** stops it, and without an answer they close one by one. (#50)
- [ ] **25. Close Chrome with half-written text in a page, then with a running download.** Chrome asks first, and nothing is lost without your answer. (#50)
- [ ] **26. Over SSH, run `while sleep 0.1; do pkill -STOP chrome; done`. Close Chrome, wait 5 seconds and choose Close again.** **Force close** is offered and ends it. Stop the command. Chrome starts again with its favorites. (#50)
- [ ] **27. Install, stop, update and remove an app in Add or remove apps.** The percentage moves. Stop leaves nothing behind, and each step ends with a message. (#58)
- [ ] **28. In Settings → System → Updates press Debian and Chrome, then restart.** It says how many packages there are, installs only after your OK, and the menu comes back. `cat /etc/apt/sources.list` names Debian's servers, also after an installation without network. (#57)

## More on the laptop

### Hardware

- [ ] **29. Run `lspci`, `lsusb` and `ls /dev/cec*`, and open About this device.** Write down the models of the laptop and the TV. Without `/dev/cec0` the TV remote cannot work on this laptop. (#1, #12)
- [ ] **30. Start the USB stick with Secure Boot off as well.** It starts too. (#1)
- [ ] **31. Play a video for an hour with the lid closed.** The laptop stays on. Write down what `cat /sys/class/thermal/thermal_zone*/temp` and `cat /sys/class/power_supply/BAT*/capacity` say, in thousandths of a degree and in percent. (#1, #11)
- [ ] **32. Shut down, unplug the charger and plug it in again.** The laptop starts by itself, or it does not. Both are useful to know. (#1)
- [ ] **33. Measure a cold start, a restart and a wake, 10 times each, and the power at the wall when idle.** The [targets](requirements.md#nonfunctional-requirements) are 5, 5 and 3 seconds. (#1)

### Screen and sound

- [ ] **34. Choose another resolution and wait 15 seconds. Choose it again and press Keep.** First the old one comes back. The second time the new one stays, also after a restart. (#5)
- [ ] **35. Without the cable, keep a mode of the laptop's screen. Plug the TV in.** The picture is on the TV in its own mode. (#39)
- [ ] **36. Turn the TV off and on, in the menu and during sleep.** The picture comes back to the TV. During sleep the laptop's screen stays dark. (#27)
- [ ] **37. On a 4K TV choose 3840x2160.** The wallpaper is smooth. Write down whether the menu and a video are still quick enough. (#5, #47)
- [ ] **38. In Settings → Picture and sound → Audio output switch between the TV, the laptop and Bluetooth headphones.** All are listed by name and the sound moves at once. The quick panel names the headphones within 5 seconds. (#42, #52)
- [ ] **39. Choose the TV as the output and unplug it. Do it again after a restart and after sleep.** The laptop stays silent, apart from a short moment at most. With the cable the sound is back. (#52)
- [ ] **40. Set different volumes for the TV and the laptop and restart.** Each keeps its own. (#52)
- [ ] **41. Hold an arrow key, turn the wheel fast, and try quiet, normal and loud menu sounds.** They come without a delay and stop when you stop. (#45)

### Phone

- [ ] **42. Tap quickly, hold an arrow, then walk away from the Wi-Fi.** Taps come one by one. With a weak signal the phone shows **Waiting…**, and no old taps follow later. (#33, #40)
- [ ] **43. Open `http://pctv.local/` on an iPhone, a newer Android phone and a computer.** The page opens, also after a restart, after sleep and with a new address from the router. (#51)
- [ ] **44. Restart the laptop with a paired phone.** The page works again without a PIN. (#28)
- [ ] **45. Type in one field with two phones.** The second phone is asked before it takes over. Its arrows work without asking. (#16)

### Chrome and video

- [ ] **46. Set the size of Chrome to 125%, 150% and 175%, and restart Chrome each time.** The toolbar, the outline of the tabs and the phone's pointer fit. YouTube in TV mode still fills the screen. (#41)
- [ ] **47. Play a video on YouTube, plain and in TV mode. Go to full screen and back, also with F11.** The menu keeps its full size. The orange ring hides with the controls. Signing in works. (#18)
- [ ] **48. Play the same video in a window and in full screen.** Both are smooth. Write down roughly how each looks and the processor load in **Settings → System → Device usage**. (#17, #53)
- [ ] **49. Over a fullscreen video open the toolbar, move the phone's pointer and let the low memory warning come.** Each is visible, and the video goes on when it is gone. (#50, #53, #55)
- [ ] **50. Try Netflix and Disney+, and add a favorite with TV mode and one without the focus ring.** Note which services play. Each favorite opens the way you set it. (#1, #18)
- [ ] **51. Run `vainfo` and open `chrome://gpu`.** Write down what they say about H.264 and VP9. (#17)
- [ ] **52. Leave a film in the middle, open it again and turn on subtitles.** It offers to go on from there, and the subtitles show. (#54)

### USB drives and apps

- [ ] **53. Plug in drives with FAT32, exFAT and NTFS. Copy a file to each, then Eject.** Each opens by itself, and a message says when to unplug it. The file opens on another computer. (#54)
- [ ] **54. Unplug a test drive during a copy, then eject one with a paused video on it.** The first gives an error and leaves the original whole. Before the second is ejected, the video closes. (#54, #55)
- [ ] **55. Start each of the eight apps.** Each fills the screen and has picture and sound. Note the ones that do not. (#58)
- [ ] **56. In an app and in a game, press Home on the keyboard and the phone, and use the touchpad.** Home shows the menu and the app stays open. The phone controls the app. **Close** ends it. (#58)

### Power button and sleep

- [ ] **57. Press the power button on the sign-in screen, during a copy, in an app from Flathub and in the terminal.** The question always comes to the front, and during a copy it says that this would stop. (#55, #56)
- [ ] **58. Run `systemd-inhibit --list`. Then run `pkill -9 tv-ui` over SSH and press the button at once.** The list shows PC TV with `handle-power-key`. After the kill the laptop shuts down in order. (#56)
- [ ] **59. Set `PC_TV_SLEEP=suspend` in `~/pctv.env`, restart and sleep.** The mouse, a key and the power button wake it, and no question opens. Set `standby` again afterwards. (#1, #56)

## Later

- [ ] **60. Once a version after 0.3.0 is out, install it and cut the power three times, each within 30 seconds of the menu.** The next start brings the version before, and Settings says so. (#46)

The new texts in all languages except English also wait for a native speaker. (#10, #59, #60)
