#!/usr/bin/env python3
"""Build a native ARM64 probe and run each check in a private namespace.

The session test serves one request on loopback. The panel test expects no
display and verifies cancellation without interactive file selection.
The table and pasteboard suites run locally with the system fonts. With
--kernel, QEMU also drags text between split panes using the virtual mouse,
checks table window presentation and exercises the native file dialogs.
Use --kernel with --case editor-input, pane-input, resize-input, panel-input or
window-input to test guest editing, panes, dialogs and cross-window drops.
Use --case field-sync with --kernel for native field to NSPasteboard synchronization.
Use --case mixed-paste with --kernel for a multi-line text view and a single-line field.
Use --case field-paste with --kernel for Unicode replacement and undo before Enter.
Use --case paste-windows with --kernel for a guest clipboard round trip.
Use --case tab-drop with --kernel for a drop inside one tabbed window.
Use --case sort-input or outline-sort with --kernel for sorting and cell editing.
Use --case cell-typing with --kernel for a known failing libanyui DataGrid probe.
Active cell text is private to the grid until submission. The test expects
Undo and Redo to work before Enter, separately from model edits.
Use --case form-local for the default button cell or --kernel with --case
form-cell or form-nested for Enter routing and nested keyboard navigation.
Use --kernel with --case form-mouse, form-order or form-keys for form controls.
Use --case tab-input with --kernel for focus traversal and formatter rejection.
Use --case field-lifetime for cancellation, focus, window close and release.
Use --case scroll-zoom or amount for geometry and formatter checks. Use
--kernel with --case amount-input to enter a valid and invalid amount.
Use --case collection for a local fixed-grid test or --case collection-input with
--kernel to exercise its context menu and popover in the guest.
Use --case scroll-wheel or --case scroll-sizes for opt-in scrolling probes.
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import time
import subprocess
import sys
import tempfile

repo = Path(__file__).resolve().parents[2]
os.environ["MXE_ARCH"] = "arm64"
sys.dont_write_bytecode = True
sys.path.insert(0, str(repo / "system/mxe"))
import libraries


SUITES = {"table-suite": "table.m", "pasteboard-suite": "drag.m", "undo-suite": "undo.m", "editor-suite": "editor.m",
          "layout-suite": "layout.m"}
SCROLL_PROBES = ("scroll-wheel", "scroll-sizes")
CASES = ("gcd", "session", "panel", "tables", "scroll-table", "split", "toolbar-close", "document", "doc-window", "text-clipboard", "text-undo", "audio", *SUITES)


def build(root, work, output, cases, *, source="frameworks-arm64.m"):
    builder = libraries.Builder(repo / "third_party/llvm-runtimes", work, root, jobs=1)
    (work / "CoreFoundation").symlink_to(builder.cf / "include", target_is_directory=True)
    flags = [*builder.system, f"-ffile-prefix-map={Path.home()}=/build", "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", work,
             "-fobjc-runtime=macosx-11", "-fobjc-arc", "-fblocks", "-fconstant-cfstrings"]
    frameworks = root / "System/Library/Frameworks"
    libs = [frameworks / f"{name}.framework" / name for name in ("AppKit", "Foundation", "CoreAudio", "AudioToolbox")]
    libs.append(root / "usr/lib/libobjc.A.dylib")
    with builder.pool:
        programs = [(source, output)]
        programs.extend((SUITES[name], work / name) for name in cases if name in SUITES)
        for source, binary in programs:
            objects = builder.objects("probe", [repo / "tests/mxe" / source], flags)
            libraries.run("ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                          "11.0", "11.0", "-syslibroot", root, *objects, *libs,
                          builder.libsystem(objects, libs), "-o", binary)


def editor_input(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe editor-input")
    guest.wait(b"editor input ready", 40)
    time.sleep(.8)
    # Start at the centre, to the right of the single line. Drag to its start.
    guest.send("mouse_button 1")
    try:
        time.sleep(.25)
        for dx in (-60, -60, -56):
            guest.send(f"mouse_move {dx} 0")
            time.sleep(.2)
    finally:
        guest.send("mouse_button 0")
    time.sleep(.4)
    for key in ("ctrl-c", "home", "shift-right", "ctrl-v"):
        guest.key(key)
        time.sleep(.3)
    guest.wait(b"editor input pasted", 15)
    time.sleep(.6)
    guest.key("ctrl-y")  # German guest layout, Command-Z
    if b"PASS editor-input" not in guest.wait(guest.done, 20):
        raise RuntimeError("keyboard undo did not restore the original text")
    print("PASS guest editor mouse drag, copy, keyboard selection, paste and undo", flush=True)


def pane_input(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe pane-input")
    guest.wait(b"panes ready", 40)
    time.sleep(.8)
    # Centre of display to the disclosure triangle, child row, and back.
    for dx, dy, marker in ((-168, -110, b"expanded"), (80, 20, b"selected"), (-80, -20, b"collapsed")):
        guest.send(f"mouse_move {dx} {dy}")
        time.sleep(.3)
        guest.send("mouse_button 1")
        time.sleep(.2)
        guest.send("mouse_button 0")
        guest.wait(b"panes " + marker, 15)
        print("PASS guest outline", marker.decode(), flush=True)
        if marker == b"selected":
            guest.key("down")
            guest.wait(b"panes keyboard", 15)
            print("PASS guest outline keyboard selection", flush=True)
        time.sleep(.3)
    guest.send("mouse_move 84 85")
    time.sleep(.2)
    guest.send("mouse_move 84 85")
    time.sleep(.3)
    guest.send("mouse_button 1")
    try:
        for _ in range(4):
            time.sleep(.25)
            guest.send("mouse_move 15 0")
    finally:
        time.sleep(.2)
        guest.send("mouse_button 0")
    guest.wait(b"panes resized", 15)
    print("PASS guest constrained split divider drag", flush=True)
    time.sleep(.4)
    # The shifted item is disabled until Command-K succeeds. Invoking
    # either action out of order puts the probe into an error state.
    guest.key("ctrl-shift-k")
    time.sleep(.4)
    guest.key("ctrl-k")
    guest.wait(b"panes command", 15)
    time.sleep(.4)
    guest.key("ctrl-shift-k")
    if b"PASS pane-input" not in guest.wait(guest.done, 20):
        raise RuntimeError("menu shortcuts did not run in order")
    print("PASS guest Command-K and Shift-Command-K", flush=True)


def resize_input(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe resize-input")
    guest.wait(b"resize ready", 40)
    time.sleep(.8)
    # From the centre to two pixels inside the lower-right resize corner.
    for _ in range(2):
        guest.send("mouse_move 89 59")
        time.sleep(.3)
    guest.send("mouse_button 1")
    try:
        for _ in range(4):
            time.sleep(.25)
            guest.send("mouse_move 20 15")
    finally:
        time.sleep(.2)
        guest.send("mouse_button 0")
    result = guest.wait(guest.done, 25)
    if b"PASS resize-input" not in result or b"resize complete" not in result:
        raise RuntimeError("guest resize did not update constraints")
    print("PASS guest window resize and Auto Layout", flush=True)


def panel_input(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe panel-input")
    for marker, key in ((b"guest alert ready", "esc"), (b"guest alert canceled", "ret")):
        guest.wait(marker, 40)
        time.sleep(.8)
        guest.key(key)
    opened = rb"first_present tid=\d+ win=\d+ size=784x494\b"
    guest.wait(opened, 30)
    time.sleep(.7)
    guest.key("esc")
    guest.wait(b"guest open canceled", 30)
    guest.wait(opened, 30)
    time.sleep(.7)
    guest.key("end")
    guest.key("ret")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=784x534\b", 30)
    time.sleep(.7)
    guest.key("ret")
    if b"PASS panel-input" not in guest.wait(guest.done, 30):
        raise RuntimeError("guest panel file copy failed")
    print("PASS guest alert, canceled open and file copy through open/save dialogs", flush=True)


def window_input(guest, same_window=False):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    case = "tab-drop" if same_window else "window-input"
    guest.enter("mxe run /probe " + case)
    guest.wait(b"windows ready", 40)
    time.sleep(.8)

    def move(dx, dy, steps):
        for _ in range(steps):
            guest.send(f"mouse_move {dx} {dy}")
            time.sleep(.14)

    def click(marker):
        guest.send("mouse_button 1")
        time.sleep(.2)
        guest.send("mouse_button 0")
        guest.wait(marker, 16)
        print("PASS guest", marker.decode(), flush=True)
        time.sleep(.4)

    # Relative to screen centre, the toolbar button is at (-270, -100).
    move(-90, -33, 3)
    click(b"toolbar clicked")
    # In a single window the tabs sit below the 40-point toolbar.
    move(98, 7 if same_window else -1, 5)
    click(b"inbox opened")
    move(-85, 16 if same_window else 26, 4)
    guest.send("mouse_button 1")
    try:
        time.sleep(.25)
        move(24, 0, 1)
        guest.wait(b"local drag began", 5)
        move(24, 0, 10)
        guest.wait(b"local drag entered", 5)
    finally:
        time.sleep(.3)
        guest.send("mouse_button 0")
    guest.wait(b"local drop complete" if same_window else b"source closed", 15)
    time.sleep(.6)
    move(-54, -64 if same_window else -104, 1)
    if same_window:
        click(b"overview restored")
        move(-90, -9, 4)
    guest.send("mouse_button 1")
    time.sleep(.2)
    guest.send("mouse_button 0")
    if f"PASS {case}".encode() not in guest.wait(guest.done, 20):
        raise RuntimeError(f"post-drop checks failed for {case}")
    print(f"PASS guest {case} drop and tab switch", flush=True)


def collection_input(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe collection-input")
    guest.wait(b"collection ready", 40)
    time.sleep(.8)
    guest.send("mouse_move 0 -80")
    time.sleep(.3)
    guest.send("mouse_button 1")
    time.sleep(.2)
    guest.send("mouse_button 0")
    guest.wait(b"collection selected", 15)
    time.sleep(.4)
    guest.send("mouse_move 0 90")
    time.sleep(.3)
    guest.send("mouse_button 2")
    time.sleep(.2)
    guest.send("mouse_button 0")
    guest.wait(b"context opened", 15)
    time.sleep(.8)
    guest.key("down")
    guest.key("ret")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=160x90\b", 15)
    if b"PASS collection-input" not in guest.wait(guest.done, 20):
        raise RuntimeError("collection context menu or popover failed")
    print("PASS guest collection selection, context action and popover", flush=True)


def form_input(guest, mode):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe form-" + mode)
    steps = {
        "mouse": (("mouse", "ctrl-a x"), ("reject", "click ctrl-a 8"),
                  ("change", "click ctrl-a n"), ("previous", "shift-tab ctrl-a x"),
                  ("block", "move click ctrl-a 7"), ("click", "click")),
        "order": (("order", "tab"), ("space", "spc"), ("next", "tab"),
                  ("back", "shift-tab"), ("skip", "shift-tab")),
        "cell": (("own", "ctrl-a 4 2 ret"), ("cell", "ctrl-a 7 ret"), ("swap", "ctrl-a 8 ret")),
        "keys": (("default", "ctrl-a x ret ctrl-a 4 2 ret"), ("cancel", "esc")),
    }
    steps["nested"] = steps["order"] + (("last", "shift-tab"), ("wrap", "tab"))
    for i, (marker, keys) in enumerate(steps[mode]):
        guest.wait(b"form " + marker.encode(), 40 if not i else 15)
        for key in keys.split():
            time.sleep(.35)
            if key == "click":
                guest.send("mouse_button 1")
                time.sleep(.2)
                guest.send("mouse_button 0")
            elif key == "move":
                guest.send("mouse_move 0 70")
            else:
                guest.key(key)
    if b"PASS form-" + mode.encode() not in guest.wait(guest.done, 20):
        raise RuntimeError(f"form {mode} failed")
    print(f"PASS guest form {mode}", flush=True)


def tab_input(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe tab-input")
    for marker, keys in (
        (b"ready", "ctrl-a 4 2 tab"), (b"reverse", "ctrl-a a shift-tab"),
        (b"invalid", "ctrl-a x"), (b"reject", "tab ctrl-a 7"), (b"corrected", "tab"),
        (b"again", "shift-tab"), (b"invalid", "ctrl-a x"),
        (b"reject", "shift-tab ctrl-a 7"), (b"corrected", "shift-tab"),
    ):
        guest.wait(b"tab " + marker, 40 if marker == b"ready" else 15)
        for key in keys.split():
            time.sleep(.35)
            guest.key(key)
    if b"PASS tab-input" not in guest.wait(guest.done, 20):
        raise RuntimeError("field focus failed after correction")
    print("PASS guest Tab, Shift+Tab, rejected field and correction", flush=True)


def amount_input(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    if b"PASS scroll-zoom" not in guest.command("mxe run /probe scroll-zoom", 60):
        raise RuntimeError("zoom geometry failed")
    if b"PASS field-lifetime" not in guest.command("mxe run /probe field-lifetime", 60):
        raise RuntimeError("field undo lifetime failed")
    guest.enter("mxe run /probe amount-input")
    guest.wait(b"amount ready", 40)
    time.sleep(.8)
    guest.send("mouse_button 1")
    time.sleep(.2)
    guest.send("mouse_button 0")
    time.sleep(.3)
    for key in ("ctrl-a", "9", "esc"):
        guest.key(key)
        time.sleep(.25)
    guest.wait(b"amount cancelled", 15)
    for key in ("ctrl-a", "x", "ret", "ctrl-a", "4", "2", "3", "ctrl-y", "ctrl-y", "ctrl-shift-y", "ret"):
        guest.key(key)
        time.sleep(.25)
    guest.wait(b"amount undo", 15)
    guest.key("ctrl-y")
    guest.wait(b"amount redo", 15)
    guest.key("ctrl-shift-y")
    if b"PASS amount-input" not in guest.wait(guest.done, 20):
        raise RuntimeError("formatted numeric field did not submit exactly once")
    print("PASS guest zoom geometry, numeric text field, undo and redo", flush=True)


def large_input(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe large-input")
    for marker, key in ((b"ready", "end"), (b"bottom", "up"), (b"previous", "home")):
        guest.wait(b"large " + marker, 40 if key == "end" else 15)
        guest.key(key)
    if b"PASS large-input" not in guest.wait(guest.done, 20):
        raise RuntimeError("keyboard scrolling in split pane failed")
    print("PASS guest End/Up/Home within scrollable split pane", flush=True)


def sort_input(guest, tree=False, typing=False):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    case = "outline-sort" if tree else "sort-input"
    guest.enter("mxe run /probe " + case)
    guest.wait(b"sort ready", 40)
    time.sleep(.8)
    guest.send("mouse_move -80 -76")
    for step in (b"ascending", b"descending", b"numeric", None):
        if step == b"numeric":
            guest.send("mouse_move 80 0")
            time.sleep(.2)
            guest.send("mouse_move 80 0")
        time.sleep(.5)
        guest.send("mouse_button 1")
        time.sleep(.2)
        guest.send("mouse_button 0")
        if step:
            guest.wait(b"sort " + step, 15)
    guest.wait(b"sort complete", 15)
    print("PASS guest header sorting, numeric order and tie breaking", flush=True)
    time.sleep(.5)
    guest.send("mouse_move -80 0")
    time.sleep(.2)
    guest.send(f"mouse_move -80 {44 if tree else 24}")
    time.sleep(.3)
    guest.send("mouse_button 1")
    time.sleep(.2)
    guest.send("mouse_button 0")
    guest.wait(b"row selected", 15)
    guest.key("down")
    guest.wait(b"row keyboard", 15)
    guest.key("ret")
    time.sleep(.45)
    if typing:
        # In the active cell, "oax" -> "oa" -> "o" -> "oa", then submit "oak".
        for key in ("o", "a", "x", "ctrl-y", "ctrl-y", "ctrl-shift-y", "k", "ret"):
            guest.key(key)
            time.sleep(.2)
        result = guest.wait(rb"row undo|cell mismatch.*", 15)
        if b"cell mismatch" in result:
            raise RuntimeError("active cell did not undo and redo before Enter")
    else:
        guest.enter("oak")
        guest.wait(b"row undo", 15)
    guest.key("ctrl-y")
    guest.wait(b"row redo", 15)
    guest.key("ctrl-shift-y")
    if f"PASS {case}".encode() not in guest.wait(guest.done, 20):
        raise RuntimeError(f"cell edit failed after sorting in {case}")
    print(f"PASS guest {case} keyboard selection, cell editing, undo and redo", flush=True)


def field_sync(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe field-sync")
    for label in (b"ascii", b"unicode", b"cut"):
        guest.wait(b"field sync " + label + b" ready", 40)
        time.sleep(.6)
        guest.key("ctrl-a")
        time.sleep(.25)
        guest.key("ctrl-x" if label == b"cut" else "ctrl-c")
        result = guest.wait(b"field sync " + label + rb" (ok|missing)", 12)
        if b"missing" in result:
            raise RuntimeError(f"NSPasteboard failed for {label.decode()}")
    if b"PASS field-sync" not in guest.wait(guest.done, 20):
        raise RuntimeError("native field copy did not reach NSPasteboard")
    print("PASS guest native field copy and cut to NSPasteboard, ASCII and Unicode", flush=True)


def mixed_paste(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe mixed-paste")
    for marker, keys in (
        (b"copy", "ctrl-c"), (b"cut", "ctrl-x"),
        (b"undo", "ctrl-y"), (b"redo", "ctrl-shift-y"),
        (b"field", "ctrl-a ctrl-v"), (b"back", "ctrl-y"),
        (b"forward", "ctrl-shift-y"), (b"return", "ctrl-a ctrl-c"),
        (b"paste", "ctrl-v"), (b"revert", "ctrl-y"), (b"repeat", "ctrl-shift-y"),
    ):
        guest.wait(b"mixed " + marker, 40 if marker == b"copy" else 15)
        for key in keys.split():
            time.sleep(.4)
            guest.key(key)
    if b"PASS mixed-paste" not in guest.wait(guest.done, 20):
        raise RuntimeError("mixed clipboard round trip failed")
    print("PASS guest multi-line selection, clipboard round trip, undo and redo", flush=True)


def field_paste(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe field-paste")
    guest.wait(b"field paste ready", 40)
    time.sleep(.8)
    guest.send("mouse_button 1")
    time.sleep(.2)
    guest.send("mouse_button 0")
    # Leave the first and last Unicode characters intact.
    for key in ("home", "right", "shift-right", "shift-right", "shift-right", "ctrl-v"):
        time.sleep(.2)
        guest.key(key)
    guest.wait(b"field paste undo", 15)
    guest.key("ctrl-y")
    guest.wait(b"field paste redo", 15)
    guest.key("ctrl-shift-y")
    guest.wait(b"field paste copy", 15)
    for key in ("ctrl-a", "ctrl-c", "end", "ctrl-v"):
        time.sleep(.25)
        guest.key(key)
    guest.wait(b"field paste restore", 15)
    guest.key("ctrl-y")
    guest.wait(b"field paste submit", 15)
    guest.key("ret")
    if b"PASS field-paste" not in guest.wait(guest.done, 20):
        raise RuntimeError("field paste submission failed")
    print("PASS guest Unicode replacement, undo, redo and clipboard readback", flush=True)


def paste_windows(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    guest.enter("mxe run /probe paste-windows")
    guest.wait(b"paste windows ready", 40)
    time.sleep(.8)

    def focus(dx, steps):
        for _ in range(steps):
            guest.send(f"mouse_move {dx} 0")
            time.sleep(.15)
        guest.send("mouse_button 1")
        time.sleep(.2)
        guest.send("mouse_button 0")
        time.sleep(.4)

    focus(-75, 2)
    guest.key("ctrl-a")
    guest.key("ctrl-c")
    time.sleep(.4)
    focus(75, 4)
    guest.wait(b"paste windows copied", 15)
    guest.key("ctrl-v")
    guest.wait(b"paste windows return", 15)
    time.sleep(.6)
    focus(-75, 4)
    guest.key("ctrl-a")
    guest.key("ctrl-v")
    if b"PASS paste-windows" not in guest.wait(guest.done, 20):
        raise RuntimeError("guest clipboard round trip failed")
    print("PASS guest cross-window copy and pasteboard return", flush=True)


GUEST_CASES = {"paste-windows": paste_windows,
               "field-sync": field_sync,
               "mixed-paste": mixed_paste,
               "form-cell": lambda guest: form_input(guest, "cell"),
               "form-nested": lambda guest: form_input(guest, "nested"),
               "form-mouse": lambda guest: form_input(guest, "mouse"),
               "form-order": lambda guest: form_input(guest, "order"),
               "form-keys": lambda guest: form_input(guest, "keys"),
               "tab-input": tab_input,
               "field-paste": field_paste,
               "cell-typing": lambda guest: sort_input(guest, typing=True),
               "large-input": large_input,
               "outline-sort": lambda guest: sort_input(guest, tree=True),
               "tab-drop": lambda guest: window_input(guest, same_window=True),
               "sort-input": sort_input, "amount-input": amount_input, "collection-input": collection_input, "window-input": window_input, "editor-input": editor_input, "pane-input": pane_input,
               "resize-input": resize_input, "panel-input": panel_input}


def desktop(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    # The virtio mouse begins at screen centre. The window is centred too.
    guest.enter("mxe run /probe drag")
    guest.wait(rb"local drag ready", 40)
    time.sleep(.5)
    guest.send("mouse_move -110 0")
    time.sleep(.3)
    guest.send("mouse_button 1")
    try:
        time.sleep(.3)
        guest.send("mouse_move 24 0")
        guest.wait(rb"local drag began", 5)
        for _ in range(10):
            guest.send("mouse_move 18 0")
            time.sleep(.1)
        guest.wait(rb"local drag entered", 5)
        time.sleep(.4)
    finally:
        guest.send("mouse_button 0")
    if b"PASS drag" not in guest.wait(guest.done, 30):
        raise RuntimeError("local drop did not finish")
    print("PASS guest toolbar, split and local drag", flush=True)
    time.sleep(.8)  # Return keyboard focus to Terminal before typing the next command.

    for name in ("gcd", "session", "tables", "scroll-table", "toolbar-close", "document", "text-clipboard", "text-undo", "audio"):
        data = guest.command("mxe run /probe " + name, 120)
        if b"spawn: '/System/mxe/bin/mxe-host'" not in data or f"PASS {name}".encode() not in data:
            raise RuntimeError(f"missing guest result for {name}")
        if name == "tables":
            owner = re.search(rb"spawn: '/System/bin/mxe' -> T(\d+) ", data)
            if not owner or not re.search(rb"first_present tid=" + owner[1] + rb" win=\d+ size=430x170\b", data):
                raise RuntimeError("no table window presented by this MXE process")
        print(f"PASS guest {name}", flush=True)

    guest.enter("mxe run /probe menu-keys")
    # German guest layout maps physical Y to Z, MXE maps Control to Command.
    for marker, key in ((b"menu undo ready", "ctrl-y"), (b"menu redo ready", "ctrl-shift-y")):
        guest.wait(marker, 40)
        time.sleep(.8)
        guest.key(key)
    if b"PASS menu-keys" not in guest.wait(guest.done, 30):
        raise RuntimeError("menu keyboard undo and redo did not finish")
    print("PASS guest Edit menu shortcuts", flush=True)
    time.sleep(.8)

    guest.enter("mxe run /probe doc-prompt")
    for marker, key in ((b"prompt cancel", "esc"), (b"prompt save", "ret")):
        guest.wait(marker, 30)
        time.sleep(.8)
        guest.key(key)
    if b"PASS doc-prompt" not in guest.wait(guest.done, 30):
        raise RuntimeError("document save and reopen did not finish")
    print("PASS guest document prompts and reopen", flush=True)
    time.sleep(.8)

    guest.enter("mxe run /probe picker")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=784x494\b", 30)
    time.sleep(.65)
    guest.key("end")
    guest.key("ret")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=784x534\b", 30)
    time.sleep(.65)
    guest.key("ret")
    if b"PASS picker" not in guest.wait(guest.done, 30):
        raise RuntimeError("missing open and save selections")
    print("PASS guest picker", flush=True)


def guest_test(work, program, args, run=desktop, *, wav=False, resolution=None, scale_tool=None):
    from mxe_native_arm64 import image
    root = work / "add"
    (root / "picker").mkdir(parents=True)
    (root / "picker/input.txt").write_text("input")
    shutil.copyfile(program, root / "probe")
    if scale_tool:
        shutil.copyfile(scale_tool, root / "scale")
    if args.host:
        folder = root / "System/mxe/bin"
        folder.mkdir(parents=True)
        shutil.copyfile(args.host, folder / "mxe-host")
    disk = work / "test.img"
    shutil.copyfile(args.image, disk)
    size, remain = divmod(disk.stat().st_size, 1024**2)
    if remain:
        raise ValueError("Expected a raw anyOS disk with a whole number of MiB")
    subprocess.run([args.mkimage.resolve(), "--arm64", "--image-size", str(size),
                    "--sysroot", "add", "--output", disk.name], cwd=work, check=True,
                   stdout=subprocess.DEVNULL)
    image.check(work, args.kernel, run, cpu="max", memory="2G", wav=wav, resolution=resolution)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("tree", type=Path, help="System/mxe directory from a full ARM64 MXE build")
    cli.add_argument("--host", type=Path, help="override mxe-host")
    cli.add_argument("--emit", type=Path, help="keep the Mach-O probe for guest testing")
    cli.add_argument("--case", choices=CASES + ("collection", "scroll-zoom", "amount", "field-lifetime", "form-local") + SCROLL_PROBES + tuple(GUEST_CASES))
    base = Path("build/arm64")
    cli.add_argument("--kernel", type=Path, help="also test GCD, loopback, tables, drag and file selections on a disposable disk")
    cli.add_argument("--image", type=Path, default=base / "anyos-mxe.img")
    cli.add_argument("--mkimage", type=Path, default=base / "tools/mkimage")
    args = cli.parse_args()
    if args.case in GUEST_CASES:
        if not args.kernel:
            cli.error(f"{args.case} requires --kernel and an isolated guest")
    elif args.case and args.kernel:
        cli.error("--case selects an isolated host test only")
    root = args.tree.resolve() / "root-arm64"
    host = (args.host or args.tree / "bin/mxe-host").resolve()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        program = (args.emit or work / "probe-arm64").resolve()
        cases = [args.case] if args.case else CASES
        source = "scroll-options-arm64.m" if args.case in SCROLL_PROBES else "frameworks-arm64.m"
        if args.case in ("collection", "collection-input"):
            source = "collection-arm64.m"
        if args.case in ("amount", "scroll-zoom", "amount-input", "field-lifetime", "tab-input") or (args.case or "").startswith("form-"):
            source = "zoom-field-arm64.m"
        build(root, work, program, cases, source=source)
        if args.case in GUEST_CASES:
            guest_test(work, program, args, GUEST_CASES[args.case])
            return
        failed = []
        for name in cases:
            suite = name in SUITES
            binary = work / name if suite else program
            cmd = ["bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--cap-drop", "ALL",
                   "--clearenv", "--setenv", "HOME", "/tmp", "--setenv", "TMPDIR", "/tmp",
                   "--setenv", "MXE_ROOT", "/mxe", "--ro-bind", root, "/mxe",
                   "--setenv", "MXE_FONTS", "/fonts", "--ro-bind", repo / "sysroot/System/fonts", "/fonts",
                   "--ro-bind", host, "/host", "--ro-bind", binary, "/probe",
                   "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp",
                   "--chdir", "/tmp", "--", "/host", "/probe"]
            if not suite:
                cmd.append(name)
            try:
                result = subprocess.run(cmd, check=True, timeout=15, stdin=subprocess.DEVNULL,
                                        stdout=subprocess.PIPE)
                expected = rb"(?:(?:drag|undo|editor|layout): )?[1-9][0-9]* checks, 0 failures" if suite else f"PASS {name}".encode()
                if not any(re.fullmatch(expected, line) for line in result.stdout.splitlines()):
                    raise RuntimeError(f"missing result for {name}: {result.stdout!r}")
                print(f"PASS {name}", flush=True)
            except (RuntimeError, subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
                print(error, file=sys.stderr)
                failed.append(name)
        if failed:
            sys.exit("Failed: " + ", ".join(failed))
        if args.kernel:
            guest_test(work, program, args)


if __name__ == "__main__":
    main()
