#!/usr/bin/python3
"""A local shell with a touch keyboard for the TV display."""
import os
import gi

gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
gi.require_version("Vte", "2.91")
from gi.repository import Gdk, GLib, Gtk, Vte

window = Gtk.Window(title="PC TV")
window.connect("destroy", Gtk.main_quit)
layout = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
window.add(layout)
terminal = Vte.Terminal()
terminal.set_font_scale(1.5)
terminal.connect("child-exited", lambda *_: window.destroy())
layout.pack_start(terminal, True, True, 0)
keyboard = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=3)
layout.pack_end(keyboard, False, False, 0)


def physical_key(_, event):
    if event.keyval in (Gdk.KEY_Home, Gdk.KEY_KP_Home):
        window.destroy()
        return True
    if event.keyval == Gdk.KEY_F12:
        keyboard.set_visible(not keyboard.get_visible())
        return True
    return False


def send(_, value):
    terminal.feed_child(value.encode())
    terminal.grab_focus()


def row():
    box = Gtk.Box(homogeneous=True, spacing=3)
    keyboard.add(box)
    return box


def key(box, label, action, *args):
    button = Gtk.Button(label=label)
    button.set_can_focus(False)
    button.set_size_request(-1, 42)
    button.connect("clicked", action, *args)
    box.add(button)
    return button


letters = []
for line in ["1234567890-=", "qwertyuiop[]", "asdfghjkl;'\\", "zxcvbnm,./`~",
             "!@#$%^&*()_+", '{}:"|<>?']:
    box = row()
    for char in line:
        button = key(box, char, lambda b: send(b, b.get_label()))
        if char.isalpha():
            letters.append(button)


def shift(_):
    for letter in letters:
        letter.set_label(letter.get_label().swapcase())


box = row()
key(box, "⇧", shift)
for label, value in [("Esc", "\x1b"), ("Tab", "\t"), ("Ctrl+C", "\x03"), ("←", "\x1b[D"),
                     ("↑", "\x1b[A"), ("↓", "\x1b[B"), ("→", "\x1b[C"), ("Space", " "),
                     ("⌫", "\x7f"), ("Enter", "\r")]:
    key(box, label, send, value)
key(box, "Home", lambda _: window.destroy())
window.connect("key-press-event", physical_key)
window.fullscreen()
window.show_all()
terminal.grab_focus()
terminal.spawn_sync(Vte.PtyFlags.DEFAULT, os.path.expanduser("~"), ["/bin/bash", "-i"],
                    None, GLib.SpawnFlags.DEFAULT, None, None)
Gtk.main()
