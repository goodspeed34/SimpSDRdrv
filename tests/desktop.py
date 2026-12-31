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


def exercise(process, env, present=None):
    url = process.stdout.readline().decode().strip().split()[-1]
    peer = wait(lambda: watcher.peer)
    props = dbus.Interface(peer, "org.freedesktop.DBus.Properties")
    def color():
        icon = props.Get("org.kde.StatusNotifierItem", "IconName")
        return Path(str(icon)).read_text()

    if present is None:
        assert "#ed4545" in color()
    else:
        wait(lambda: "#24ce65" in color())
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
    if present:
        def state():
            with urllib.request.urlopen(url+"events", timeout=2) as response:
                rows = []
                for line in response:
                    if line.startswith(b"data: ready"):
                        break
                    if line.startswith(b"data: "):
                        rows.append(line[6:].strip())
                return rows
        assert state()[0].startswith(b"live|")
        marker = present.with_name("blocked")
        present.unlink()
        wait(lambda: marker.exists() and marker.read_text())
        start = time.monotonic()
        wait(lambda: "#ed4545" in color())
        down = state()
        assert down[0].startswith(b"wait|") and b"pll|" in down, down[:2]
        assert time.monotonic() - start < 2
        assert not Path("/proc", marker.read_text()).exists()
        assert "SimpSDR V7 disconnected" in labels()
        present.touch()
        wait(lambda: "#24ce65" in color())
        assert state()[0].startswith(b"live|")
        print("Blocked USB read, disconnected state, red tray, auto-reconnect and green tray passed")
    close_window(decoder)
    wait(lambda: not window("SimpSDRdrv · Decoder"))
    close_window(main)
    wait(lambda: not window("SimpSDRdrv · V7"))
    assert process.poll() is None
    # A hidden receiver still owns the hardware. A second desktop launch
    # should display a warning without starting another server.
    duplicate = sp.Popen([process.args[0], "--demo"], env=env,
                         stdout=sp.PIPE, stderr=sp.PIPE)
    try:
        warning = wait(lambda: window("SimpSDRdrv already running"))
        assert not window("SimpSDRdrv · V7")
        close_window(warning)
        output, error = duplicate.communicate(timeout=5)
        assert duplicate.returncode == 1 and not output
        assert url.encode() in error and b"already running" in error
    finally:
        if duplicate.poll() is None:
            duplicate.terminate()
            duplicate.wait(timeout=5)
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
        args = [os.getenv("EXE", "target/release/SimpSDRdrv")]
        present = None
        if os.getenv("TEST_UNPLUG"):
            if list(Path("/dev").glob("ttyACM*")):
                raise RuntimeError("Disconnect serial hardware before the simulated USB test")
            present = Path(home, "present")
            present.touch()
            lib = Path(home, "unplug.so")
            sp.check_call(["cc", "-shared", "-fPIC", "tests/unplug.c", "-o", lib])
            env.update(LD_PRELOAD=str(lib), V7_TEST_PRESENT=str(present),
                       V7_TEST_BLOCKED=str(present.with_name("blocked")))
        else:
            args.append("--demo")
        proc = sp.Popen(args, env=env, stdout=sp.PIPE)
        try:
            exercise(proc, env, present)
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)
