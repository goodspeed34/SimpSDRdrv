"""Local WebView host. The decoder is a second window on the same receiver."""
import sys

url = sys.argv[1]
modes = ("CW", "FT8", "FT4", "WSPR")
title = "SimpSDRdrv · Decoder"


def decoder_url(mode):
    return url + "#decoder-" + mode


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
    decoder = None

    def closed(*_):
        global decoder
        decoder = None

    def open_decoder(manager, message):
        global decoder
        mode = message.get_js_value().to_string()
        if mode not in modes:
            return
        if decoder is None:
            decoder = Gtk.Window(title=title)
            decoder.set_default_size(1080, 610)
            decoder.connect("destroy", closed)
            decoder.add(WebKit2.WebView())
            decoder.show_all()
        decoder.get_child().load_uri(decoder_url(mode))
        decoder.present()

    manager = WebKit2.UserContentManager()
    manager.connect("script-message-received::decoder", open_decoder)
    manager.register_script_message_handler("decoder")
    view = WebKit2.WebView.new_with_user_content_manager(manager)
    window.add(view)
    view.load_uri(url)
    window.show_all()
    Gtk.main()
else:
    import threading

    class Host:
        def __init__(self):
            self._decoder = None
            self._lock = threading.Lock()

        def _closed(self, *_):
            self._decoder = None

        def open_decoder(self, mode):
            if mode not in modes:
                return
            with self._lock:
                if self._decoder is None:
                    self._decoder = webview.create_window(
                        title, decoder_url(mode), width=1080, height=610
                    )
                    self._decoder.events.closed += self._closed
                else:
                    self._decoder.load_url(decoder_url(mode))
                    self._decoder.restore()
                    self._decoder.show()

        def _shutdown(self, *_):
            if self._decoder:
                self._decoder.destroy()

    host = Host()
    main = webview.create_window(
        "SimpSDRdrv · V7", url, width=1280, height=840, js_api=host
    )
    main.events.closed += host._shutdown
    webview.start()
