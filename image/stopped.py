#!/usr/bin/python3
"""Shown by session.sh when the menu keeps crashing. Ending it well starts the menu again."""
import os
import subprocess
import gi

gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, Gtk

window = Gtk.Window(title="PC TV")
# Only Try again ends it well. A closed window may be a lost screen.
window.connect("destroy", lambda _: os._exit(1))
style = Gtk.CssProvider()
style.load_from_data(b"window { background: #0B1417 } label { color: white; font-size: 32px }"
                     b"button { background: #2C434B; padding: 18px 32px }"
                     b"button:focus { background: #FFB37A }"
                     b"button:focus label { color: #0B1417 }")
Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), style,
                                         Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
layout = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=48, valign=Gtk.Align.CENTER)
window.add(layout)
layout.add(Gtk.Label(label="The PC TV menu stopped several times in a row.\n"
                           "Your files and settings are not affected. Details: ~/tv-ui.log"))
row = Gtk.Box(spacing=24, halign=Gtk.Align.CENTER)
layout.add(row)


def restart(_):
    subprocess.Popen(["systemctl", "--no-ask-password", "reboot"])


def terminal(_):
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "terminal.py")
    subprocess.Popen(["/usr/bin/python3", path])


buttons = [("Try again", lambda _: os._exit(0)), ("Restart the computer", restart)]
# Where the menu asks for the password at its start, see signin.rs, a shell here
# would be a way around it. The one on Ctrl+Alt+F2 asks for the password too.
config = os.environ.get("XDG_CONFIG_HOME", "")
if not os.path.isabs(config):
    config = os.path.expanduser("~/.config")
if not os.path.lexists(os.path.join(config, "pc-tv-port", "sign-in")):
    buttons.append(("Terminal", terminal))
for text, action in buttons:
    button = Gtk.Button(label=text)
    button.connect("clicked", action)
    row.add(button)
window.fullscreen()
window.show_all()
Gtk.main()
