#!/usr/bin/python3
"""A Linux program with a window that copies on a click, for the clipboard bridge.
Needs python3-xlib. clipboard_probe.py MODE [TEXT]
  copy    answers properly            parts   sends 200 KB of HTML in parts
  silent  never answers               dies    ends after the first part
  long    offers 100 KB of text across the former 64 KiB limit
  empty   offers a text without a single letter
  secret  marks its text as a password
  spy     asks for the clipboard each 200 ms and prints what changes"""
import sys, time
from Xlib import X, display
from Xlib.protocol import event

mode = sys.argv[1]
text = (sys.argv[2] if len(sys.argv) > 2 else "from Linux: äöü €").encode()
d = display.Display()
w = d.screen().root.create_window(80, 80, 360, 120, 0, d.screen().root_depth, X.CopyFromParent,
                                  background_pixel=0x3366aa,
                                  event_mask=X.ButtonPressMask | X.KeyPressMask | X.PropertyChangeMask)
w.set_wm_name("clipboard " + mode)
w.map()
atom = d.intern_atom
CLIPBOARD, TARGETS, UTF8, HTML, INCR, SECRET, MINE = map(
    atom, ("CLIPBOARD", "TARGETS", "UTF8_STRING", "text/html", "INCR", "x-kde-passwordManagerHint", "PROBE"))
if mode == "long":
    text = b"0123456789abcdef" * 6400
elif mode == "empty":
    text = b""
html = b"<b>" + text + b"</b>" + b"<!--" + b"x" * 200000 + b"-->"
parts = {}


def say(*words):
    print("probe", mode, *words, flush=True)


def serve(e):
    place = e.property or e.target
    formats = [TARGETS, UTF8] + ([HTML] if mode in ("parts", "dies") else []) + ([SECRET] if mode == "secret" else [])
    if mode == "silent":
        return say("asked, says nothing")
    if e.target == TARGETS:
        e.requestor.change_property(place, 4, 32, formats)
    elif e.target == UTF8 and mode != "dies":
        e.requestor.change_property(place, UTF8, 8, text)
    elif e.target in (HTML, UTF8) and mode in ("parts", "dies"):
        e.requestor.change_attributes(event_mask=X.PropertyChangeMask)
        e.requestor.change_property(place, INCR, 32, [len(html)])
        parts[(e.requestor.id, place)] = (e.requestor, e.target, [html[i:i + 50000] for i in range(0, len(html), 50000)] + [b""])
    else:
        place = X.NONE
    e.requestor.send_event(event.SelectionNotify(
        time=e.time, requestor=e.requestor, selection=e.selection, target=e.target, property=place))
    d.flush()


if mode == "spy":
    last = None
while True:
    if mode == "spy":
        w.convert_selection(CLIPBOARD, UTF8, MINE, X.CurrentTime)
        d.flush()
        time.sleep(0.2)
    while mode != "spy" or d.pending_events():
        e = d.next_event()
        if e.type in (X.ButtonPress, X.KeyPress) and mode != "spy":
            w.set_selection_owner(CLIPBOARD, e.time)
            d.flush()
            say("copied")
        elif e.type == X.SelectionRequest:
            serve(e)
        elif e.type == X.SelectionClear:
            say("somebody else has copied")
        elif e.type == X.SelectionNotify and mode == "spy":
            got = w.get_full_property(MINE, X.AnyPropertyType) if e.property else None
            got = got.value if got else None
            if got != last:
                last = got
                say("sees", got)
        elif e.type == X.PropertyNotify and e.state == X.PropertyDelete and (e.window.id, e.atom) in parts:
            requestor, target, left = parts[(e.window.id, e.atom)]
            requestor.change_property(e.atom, target, 8, left.pop(0))
            d.flush()
            if mode == "dies":
                say("ends")
                sys.exit(0)
            if not left:
                del parts[(e.window.id, e.atom)]
                say("sent all parts")
