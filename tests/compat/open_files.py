#!/usr/bin/env python3
"""Downloads open with the right program, for an ordinary user, with spaces
and umlauts in their names. Documents and Downloads come back.

The files are small stand-ins: what counts is the program that is started."""
import struct
import subprocess
import tempfile
import time
from pathlib import Path

from linux_gui import boot, parser
from overlay_files import inject
from qmp_mouse import pointer
from run import check

FILES = {
    "Bild für Oma.png": ("Image Viewer.app", b"\x89PNG\r\n\x1a\n"),
    "Müllers Spiel 2.exe": ("/System/bin/wxe", b"MZ"),
    "Größe & Maß (1).msi": ("/System/bin/wxe", b"\xd0\xcf\x11\xe0"),
    "Mac Übung.dmg": ("/System/bin/mxe", b"koly"),
    "Äpfel.APK": ("/System/bin/axe", b"PK\x03\x04"),
}
NOTICE = rb"\[sessionhost/launch\] spawn path='/Applications/Finder.app'"


def elf():
    """A Linux program: it names a dynamic linker."""
    head = b"\x7fELF\x02\x01\x01" + bytes(9) + struct.pack("<HHIQQQIHHHHHH", 2, 62, 1, 0x400000, 64, 0, 0, 64, 56, 1, 0, 0, 0)
    return head + struct.pack("<IIQQQQQQ", 3, 4, 120, 0, 0, 28, 28, 1) + b"/lib64/ld-linux-x86-64.so.2\0"


def prepare(work):
    files = work / "check"
    files.mkdir()
    for name, (_, data) in FILES.items():
        (files / name).write_bytes(data)
    (files / "Linux Prüfung").write_bytes(elf())
    (files / "Daten.xyz").write_bytes(b"data")
    (files / "Skizze für Ämter.abc").write_bytes(b"data")
    (files / "Ohne Endung").write_bytes(b"data")
    app = files / "Zeichner Übung.app"
    app.mkdir()
    (app / "Info.conf").write_text("id=x\nname=Zeichner\nexec=run\nopens=.abc *\n", encoding="utf-8")
    (app / "run").write_bytes(b"\x50\x48" + bytes(64))
    home = "/Users/$USER"
    scripts = {f"f{i}": f'/System/bin/open --choose {{}}/{name}' for i, name in enumerate(FILES)}
    scripts |= {"linux": "/System/bin/open --choose {}/Linux Prüfung", "ask": "/System/bin/open --choose {}/Daten.xyz",
                "sketch": "/System/bin/open --choose {}/Skizze für Ämter.abc",
                "type": "/System/bin/open --choose --type image/png {}/Ohne Endung"}
    for name, line in scripts.items():
        (files / f"{name}.sh").write_text(line.replace("{}", "/check") + "\n", encoding="utf-8")
    (files / "own.sh").write_text(f"mkdir {home}/Applications\ncp -r \"/check/Zeichner Übung.app\" {home}/Applications\n"
                                  f"open --refresh {home}/Applications\n", encoding="utf-8")
    return files


def exercise(guest, socket):
    guest.open_terminal()
    time.sleep(1)
    guest.wait(rb"\[confd\] file types: \d+ changes to programs in \d+ ms", 60)

    def script(name, wanted):
        guest.enter(f"sh /check/{name}.sh")
        guest.wait(wanted, 30)
        time.sleep(1.5)
        guest.screenshot(name)
        guest.key("esc")
        time.sleep(.7)

    def folders():
        guest.enter("ls -l /Users/$USER")
        for name in (b"Documents", b"Downloads"):
            guest.wait(rb"drwx------ brian[^\n]*" + name, 20)
        time.sleep(1)

    folders()
    print("PASS Documents and Downloads belong to the user")
    for index, (name, (program, _)) in enumerate(FILES.items()):
        wanted = program if program.startswith("/") else "/Applications/" + program
        script(f"f{index}", rb"\[sessionhost/launch\] spawn path='" + wanted.encode() + b"'")
        print("PASS", name, "->", wanted)
    script("type", rb"spawn path='/Applications/Image Viewer.app'")
    script("linux", NOTICE)
    guest.key("alt-f4")
    script("ask", rb"create_window tid=\d+ win=\d+ size=380x420")
    guest.key("alt-f4")  # the Finder, the terminal is below
    time.sleep(1)
    # Again, now with "Always use for this file type"
    guest.enter("sh /check/ask.sh")
    guest.wait(rb"create_window tid=\d+ win=\d+ size=380x420", 30)
    time.sleep(1.5)
    with pointer(guest, socket) as mouse:
        for place in [(380, 283), (342, 568), (648, 597)]:
            mouse(place, "left-down", "left-up", (900, 700))
            time.sleep(.8)
    guest.wait(rb"spawn path='/Applications/Notepad.app'", 20)
    time.sleep(1.5)
    guest.screenshot("always")
    guest.key("esc")
    time.sleep(1)
    guest.key("alt-f4")
    time.sleep(1)
    script("ask", rb"spawn path='/Applications/Notepad.app'")
    print("PASS the choice of the user stays")
    guest.enter("sh /check/own.sh")
    time.sleep(5)
    script("sketch", "spawn path='/Users/brian/Applications/Zeichner Übung.app'".encode())
    print("PASS a program of the user opens the type it names")
    guest.enter("rm -r /Users/$USER/Downloads")
    guest.enter("rm -r /Users/$USER/Documents")
    time.sleep(22)
    folders()
    print("PASS deleted folders come back")
    check(b"panicked" not in guest.log.read_bytes(), "a program ended unexpectedly")
    print("PASS downloads open with their layer")


if __name__ == "__main__":
    cli = parser()
    args = cli.parse_args()
    if not args.image:
        cli.error("provide --image")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        disk = work / "disk.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", args.image.resolve(), disk], check=True)
        inject(args.image, disk, [(prepare(work), "/check")])
        with boot(args, disk, fresh=True, standard_user=True, qmp=str(work / "qmp")) as guest:
            exercise(guest, str(work / "qmp"))
