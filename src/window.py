"""Optional native window for the local Rust server."""
import sys
url = sys.argv[1]
try:
    import webview
except ImportError:
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("WebKit2", "4.1")
    from gi.repository import Gtk, WebKit2
    window = Gtk.Window(title="SimpSDRdrv · V7")
    window.set_default_size(1280, 840)
    window.connect("destroy", Gtk.main_quit)
    view = WebKit2.WebView()
    window.add(view)
    view.load_uri(url)
    window.show_all()
    Gtk.main()
else:
    webview.create_window("SimpSDRdrv · V7", url, width=1280, height=840)
    webview.start()
