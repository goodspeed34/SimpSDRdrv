"""Linux desktop smoke test, on an isolated D-Bus and Xvfb display."""
import ctypes as c
import os
from pathlib import Path
import subprocess as sp
import tempfile
import time
import urllib.request

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib


def wait(check):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        GLib.MainContext.default().iteration(False)
        if result := check():
            return result
        time.sleep(.05)
    raise AssertionError(f"Timeout waiting for {check}")


def window(title):
    result = sp.run(["xdotool", "search", "--onlyvisible", "--name", title],
                    capture_output=True, text=True)
    return result.stdout.strip()


def close_window(wid):
    # No window manager on Xvfb. Send the standard WM_DELETE_WINDOW message.
    x = c.CDLL("libX11.so.6")
    x.XOpenDisplay.restype = c.c_void_p
    d = c.c_void_p(x.XOpenDisplay(None))
    event = (c.c_long * 24)()
    event[:8] = [33, 0, 1, d.value, int(wid), x.XInternAtom(d, b"WM_PROTOCOLS", 0),
                 32, x.XInternAtom(d, b"WM_DELETE_WINDOW", 0)]
    x.XSendEvent(d, int(wid), 0, 0, event)
    x.XSync(d, 0)
    x.XCloseDisplay(d)


class Watcher(dbus.service.Object):
    peer = None

    @dbus.service.method("org.kde.StatusNotifierWatcher", in_signature="s",
                         out_signature="", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, path, sender=None):
        self.peer = bus.get_object(sender, str(path), introspect=False)


def exercise(process):
    url = process.stdout.readline().decode().strip().split()[-1]
    peer = wait(lambda: watcher.peer)
    props = dbus.Interface(peer, "org.freedesktop.DBus.Properties")
    icon = props.Get("org.kde.StatusNotifierItem", "IconName")
    assert "#ed4545" in Path(str(icon)).read_text(), icon
    path = props.Get("org.kde.StatusNotifierItem", "Menu")
    menu = dbus.Interface(bus.get_object(peer.bus_name, path), "com.canonical.dbusmenu")

    def labels():
        _, root = menu.GetLayout(0, 1, ["label"])
        return {str(item[1].get("label", "")): item[0] for item in root[2]}

    def click(label):
        item = wait(lambda: labels().get(label))
        menu.Event(item, "clicked", dbus.Int32(0, variant_level=1), 0)

    def post(command):
        request = urllib.request.Request(url + command, method="POST",
                    headers={"X-SimpSDR": "1", "Origin": url.rstrip("/")})
        with urllib.request.urlopen(request, timeout=2) as response:
            assert response.status == 204

    main = wait(lambda: window("SimpSDRdrv · V7"))
    click("Start SpyServer")
    wait(lambda: "Stop SpyServer" in labels())
    click("Stop SpyServer")
    wait(lambda: "Start SpyServer" in labels())
    click("Allow client tuning")
    wait(lambda: "Lock tuning to driver" in labels())
    post("control/0")
    wait(lambda: "Allow client tuning" in labels())
    click("Stop decoding")
    wait(lambda: "Start decoding" in labels())
    post("skim/1")
    wait(lambda: "Stop decoding" in labels())
    time.sleep(1)
    sp.check_call(["xdotool", "mousemove", "--window", main, "150", "790", "click", "1"])
    decoder = wait(lambda: window("SimpSDRdrv · Decoder"))
    close_window(decoder)
    wait(lambda: not window("SimpSDRdrv · Decoder"))
    close_window(main)
    wait(lambda: not window("SimpSDRdrv · V7"))
    assert process.poll() is None
    click("Show receiver")
    wait(lambda: window("SimpSDRdrv · V7"))
    click("Quit SimpSDRdrv")
    assert process.wait(timeout=5) == 0
    print("Tray, SpyServer, tuning, decoding, two WebViews, hide, restore and quit passed")


if __name__ == "__main__":
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    name = dbus.service.BusName("org.kde.StatusNotifierWatcher", bus, do_not_queue=True)
    watcher = Watcher(name, "/StatusNotifierWatcher")
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, HOME=home, GDK_BACKEND="x11", GIO_USE_VFS="local",
                   LIBGL_ALWAYS_SOFTWARE="1", XDG_SESSION_TYPE="x11")
        env.pop("WAYLAND_DISPLAY", None)
        proc = sp.Popen([os.getenv("EXE", "target/release/SimpSDRdrv"), "--demo"],
                        env=env, stdout=sp.PIPE)
        try:
            exercise(proc)
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)
