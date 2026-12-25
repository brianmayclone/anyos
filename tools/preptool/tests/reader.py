#!/usr/bin/env python3
"""Use the program the way a screen reader does, through AT-SPI.

  reader.py <anyos-prep>

Runs on a screen of its own (Xvfb) with a bus of its own, without a network
and with a made-up installer, from the first page to the finished ISO file.
"""
import ctypes, hashlib, json, os, subprocess, sys, tempfile, time
from pathlib import Path

if "PREP_READER" not in os.environ:
    env = {k: v for k, v in os.environ.items() if k not in ("WAYLAND_DISPLAY", "AT_SPI_BUS_ADDRESS")}
    # The switches below are settings of the desktop. In memory they never
    # reach those of the person who runs this.
    env.update(PREP_READER="1", GDK_BACKEND="x11", GSETTINGS_BACKEND="memory", DCONF_PROFILE="/dev/null")
    run = ["xvfb-run", "-a", "-s", "-screen 0 1280x900x24", "dbus-run-session", "--", sys.executable, *sys.argv]
    sys.exit(subprocess.run(run, env=env, timeout=100).returncode)

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib

# The bus starts its parts with its own environment.
assert os.environ["GSETTINGS_BACKEND"] == "memory"
home = tempfile.TemporaryDirectory(prefix="anyos-prep-reader-")
cache = Path(home.name, "cache")
(cache / "iso").mkdir(parents=True)
data = os.urandom(3 << 20)
entries = []
for tag, date in (("v0.5.2", "2027-01-02"), ("v0.5.1", "2027-01-01")):
    at = f"https://github.com/brianmayclone/anyos/releases/download/{tag}/"
    assets = [{"name": n, "size": len(data), "browser_download_url": at + n} for n in ("anyos-x86_64.iso", "SHA256SUMS")]
    entries.append({"tag_name": tag, "published_at": date + "T00:00:00Z", "prerelease": False, "draft": False, "assets": assets})
(cache / "releases.json").write_text(json.dumps(entries))
(cache / "iso/v0.5.2.iso").write_bytes(data)
(cache / "iso/v0.5.2.sha256").write_text(f"{hashlib.sha256(data).hexdigest()}  anyos-x86_64.iso\n")

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
for name in ("IsEnabled", "ScreenReaderEnabled"):
    value = GLib.Variant("(ssv)", ("org.a11y.Status", name, GLib.Variant("b", True)))
    bus.call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Set", value, None, 0, 5000)
Atspi.init()
none = "http://127.0.0.1:9"
env = dict(os.environ, HOME=home.name, ANYOS_PREP_CACHE=str(cache), ANYOS_PREP_LANG="en", HTTPS_PROXY=none, ALL_PROXY=none)
env.pop("XDG_CONFIG_HOME", None)
program = subprocess.Popen([sys.argv[1]], env=env)

def focus_window():
    """There is no window manager that would do it."""
    x = ctypes.CDLL("libX11.so.6")
    x.XOpenDisplay.restype = ctypes.c_void_p
    x.XDefaultRootWindow.restype = ctypes.c_ulong
    x.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
    d = x.XOpenDisplay(None)
    root, parent, count = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.c_uint()
    children = ctypes.POINTER(ctypes.c_ulong)()
    x.XQueryTree.argtypes = [ctypes.c_void_p, ctypes.c_ulong] + [ctypes.c_void_p] * 4
    x.XQueryTree(d, x.XDefaultRootWindow(d), ctypes.byref(root), ctypes.byref(parent), ctypes.byref(children), ctypes.byref(count))
    size = [ctypes.c_uint() for _ in range(4)]
    for w in children[:count.value]:
        at = [ctypes.c_int(), ctypes.c_int()]
        x.XGetGeometry.argtypes = [ctypes.c_void_p, ctypes.c_ulong] + [ctypes.c_void_p] * 7
        x.XGetGeometry(d, w, *map(ctypes.byref, (root, *at, *size)))
        if size[0].value > 300:
            x.XSetInputFocus.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
            x.XSetInputFocus(d, w, 1, 0)
    x.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
    x.XSync(d, 0)

def everything():
    """Role, name, node of all parts of the window"""
    found = []
    def walk(node):
        try:
            found.append((node.get_role_name(), node.get_name() or "", node))
            for i in range(node.get_child_count()):
                walk(node.get_child_at_index(i))
        except (GLib.Error, AttributeError):
            pass
    desk = Atspi.get_desktop(0)
    for i in range(desk.get_child_count()):
        app = desk.get_child_at_index(i)
        if app and app.get_process_id() == program.pid:
            walk(app)
    return found
def wait(what, seconds=25):
    end = time.time() + seconds
    while time.time() < end:
        if found := what():
            return found
        assert program.poll() is None, "the program ended"
        time.sleep(0.1)
    raise SystemExit("not found, there is: " + "\n  ".join(f"{r}: {n}" for r, n, _ in everything()))
def part(start, role=None):
    return wait(lambda: next((n for r, t, n in everything() if t.startswith(start) and role in (None, r)), None))
def has(node, state):
    node.clear_cache()
    return node.get_state_set().contains(state)
def press(start):
    node = part(start)
    assert has(node, Atspi.StateType.ENABLED), start + " is disabled"
    assert Atspi.Action.do_action(node, 0), start
def page(title):
    node = part(title, "heading")
    wait(lambda: has(node, Atspi.StateType.FOCUSED))
    print(f"\n# {title}\n  {node.get_description()}")
    for role, name, _ in everything()[2:]:
        print(f"  [{role}] {name}")
S = Atspi.StateType
try:
    part("Hello", "heading")
    focus_window()
    page("Hello")
    press("Get started")
    page("Choose a version of anyOS")
    assert has(part("anyOS 0.5.2, Newest"), S.CHECKED)
    press("Older versions")
    part("anyOS 0.5.1")
    press("Only the newest version")
    press("Continue")
    page("Drivers from other makers")
    assert not has(part("Continue"), S.ENABLED)
    press("I confirm that")
    wait(lambda: has(part("I confirm that"), S.CHECKED) and has(part("Continue"), S.ENABLED))
    press("Continue")
    page("Which drivers do you need?")
    press("Details, Wi-Fi")
    page("Wi-Fi")
    last = [n for r, _, n in everything() if r == "check box"][-1]
    def visible():
        b, w = Atspi.Component.get_extents(last, Atspi.CoordType.WINDOW), part("Done")
        return b.height > 20 and b.y < Atspi.Component.get_extents(w, Atspi.CoordType.WINDOW).y
    assert not visible(), "the last model should be out of view"
    assert Atspi.Component.grab_focus(last)
    wait(lambda: has(last, S.FOCUSED) and visible())
    press("Done")
    press("Without drivers")
    page("Where should it go?")
    press("Create ISO")
    page("anyOS is being loaded")
    assert part("anyOS is being loaded", "progress bar")
    # Cancelling works at once, even while the program waits for a server.
    begin = time.time()
    press("Cancel")
    page("Where should it go?")
    assert time.time() - begin < 2
    press("Create ISO")
    page("Your ISO file is ready")
    result = list(Path(home.name).rglob("anyOS-0.5.2*.iso"))
    assert len(result) == 1 and result[0].read_bytes() == data
    press("Finish")
    assert program.wait(5) == 0
    print("\neverything could be read and used")
finally:
    program.kill()
    program.wait()
    home.cleanup()
