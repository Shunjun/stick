"""Produce or request one X11 clipboard image in an isolated integration display."""
import sys
import gi

gi.require_version("Gtk","3.0")
gi.require_version("Gdk","3.0")
from gi.repository import Gdk, GdkPixbuf, Gtk, GLib

clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
if sys.argv[1] == "read":
    data = clipboard.wait_for_contents(Gdk.Atom.intern("image/png", False))
    if data is None or data.get_length() <= 0:
        print("empty")
    else:
        loader = GdkPixbuf.PixbufLoader.new_with_type("png")
        loader.write(data.get_data())
        loader.close()
        image = loader.get_pixbuf()
        print(image.get_width(), image.get_height(), image.get_pixels()[0])
else:
    image = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB,True,8,389,215)
    image.fill((int(sys.argv[1])<<24)|0x57feff)
    clipboard.set_image(image)
    GLib.timeout_add_seconds(45,Gtk.main_quit)
    Gtk.main()
