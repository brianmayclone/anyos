#!/usr/bin/env python3
"""Install and start many Debian desktop applications, one short check each.

A smoke test for LXE regressions, not a replacement for the workflows in
docs/lxe/everyday-apps.md. An application passes if APT installs it, its window
appears, and nothing crashes until it has ended. A splash screen does not count
as a window. Look at the screenshots as well: they show whether it is usable.
Needs a published LXE base (common_base.py) and access to the Debian mirror. Use
--shard to split the list between guests and --only for single programs.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

from linux_gui import boot, parser, pictures
from run import check

# Name, packages, command. Applications of one group are installed together.
APPS = [
    ("GIMP", "gimp", "gimp-2.10 /opt/red.ppm"), ("Godot", "godot3", "godot3"),
    ("Inkscape", "inkscape", "inkscape"), ("Krita", "krita", "krita"),
    ("Audacity", "audacity", "audacity"), ("Blender", "blender", "blender"),
    ("KiCad", "kicad", "kicad"), ("Kdenlive", "kdenlive", "kdenlive"),
    ("LibreOffice Writer", "libreoffice-writer libreoffice-gtk3", "libreoffice --writer"),
    ("LibreOffice Calc", "libreoffice-calc libreoffice-gtk3", "libreoffice --calc"),
    ("Firefox ESR", "firefox-esr", "firefox-esr"), ("Thunderbird", "thunderbird", "thunderbird"),
    ("DB Browser for SQLite", "sqlitebrowser", "sqlitebrowser"),
    ("Mousepad", "mousepad", "mousepad /opt/note.txt"), ("Geany", "geany", "geany /opt/note.txt"),
    ("Xarchiver", "xarchiver", "xarchiver"), ("Evince", "evince", "evince"), ("Atril", "atril", "atril"),
    ("Eye of GNOME", "eog", "eog /opt/red.ppm"), ("Ristretto", "ristretto tumbler", "ristretto /opt/red.ppm"),
    ("File Roller", "file-roller", "file-roller"), ("gedit", "gedit", "gedit /opt/note.txt"),
    ("Pluma", "pluma", "pluma /opt/note.txt"), ("FeatherPad", "featherpad", "featherpad /opt/note.txt"),
    ("SciTE", "scite", "scite /opt/note.txt"), ("LXTerminal", "lxterminal", "lxterminal"),
    ("xterm", "xterm", "xterm"), ("Sakura", "sakura", "sakura"),
    ("Xfce Terminal", "xfce4-terminal", "xfce4-terminal"), ("galculator", "galculator", "galculator"),
    ("MATE Calculator", "mate-calc", "mate-calc"), ("SpeedCrunch", "speedcrunch", "speedcrunch"),
    ("Qalculate!", "qalculate-gtk", "qalculate-gtk"), ("GPicView", "gpicview", "gpicview /opt/red.ppm"),
    ("Viewnior", "viewnior", "viewnior /opt/red.ppm"), ("gThumb", "gthumb", "gthumb"),
    ("MuPDF", "mupdf", "mupdf /opt/page.pdf"), ("Xpdf", "xpdf", "xpdf"), ("Thunar", "thunar", "thunar"),
    ("PCManFM", "pcmanfm", "pcmanfm"), ("Caja", "caja", "caja --no-desktop"), ("Xfe", "xfe", "xfe"),
    ("Engrampa", "engrampa", "engrampa"), ("NEdit", "nedit", "nedit /opt/note.txt"),
    ("sxiv", "sxiv", "sxiv /opt/red.ppm"), ("qiv", "qiv", "qiv /opt/red.ppm"),
    ("Geeqie", "geeqie", "geeqie /opt/red.ppm"), ("LXImage-Qt", "lximage-qt", "lximage-qt /opt/red.ppm"),
    ("qpdfview", "qpdfview", "qpdfview"), ("Zathura", "zathura", "zathura"),
    ("QTerminal", "qterminal", "qterminal"), ("rxvt-unicode", "rxvt-unicode", "urxvt"),
    ("MATE Terminal", "mate-terminal", "mate-terminal"), ("KCalc", "kcalc", "kcalc"),
    ("Meld", "meld", "meld"), ("Diffuse", "diffuse python3-distutils", "diffuse"),
    ("GNOME Character Map", "gucharmap", "gucharmap"), ("PuTTY", "putty", "putty"),
    ("FileZilla", "filezilla", "filezilla"), ("GNOME 2048", "gnome-2048", "gnome-2048"),
    ("GNOME Mines", "gnome-mines", "gnome-mines"), ("GNOME Sudoku", "gnome-sudoku", "gnome-sudoku"),
    ("GHex", "ghex", "ghex /opt/note.txt"), ("feh", "feh", "feh /opt/red.ppm"),
    ("xloadimage", "xloadimage", "xloadimage /opt/red.ppm"),
    ("Minetest", "minetest", "minetest"), ("Warzone 2100", "warzone2100", "warzone2100"),
    # Media
    ("VLC", "vlc", "vlc"), ("mpv", "mpv", "mpv --player-operation-mode=pseudo-gui"),
    ("Celluloid", "celluloid", "celluloid"), ("Totem", "totem", "totem"),
    ("Rhythmbox", "rhythmbox", "rhythmbox"), ("Clementine", "clementine", "clementine"),
    ("Strawberry", "strawberry", "strawberry"), ("Audacious", "audacious", "audacious"),
    ("EasyTAG", "easytag", "easytag"), ("Picard", "picard", "picard"),
    ("HandBrake", "handbrake", "ghb"), ("Shotcut", "shotcut", "shotcut"),
    ("OpenShot", "openshot-qt", "openshot-qt"), ("OBS Studio", "obs-studio", "obs"),
    ("LMMS", "lmms", "lmms"), ("MuseScore 3", "musescore3", "mscore3"),
    ("Hydrogen", "hydrogen", "hydrogen"), ("Brasero", "brasero", "brasero"),
    # Pictures and construction
    ("darktable", "darktable", "darktable"), ("RawTherapee", "rawtherapee", "rawtherapee"),
    ("digiKam", "digikam", "digikam"), ("Gwenview", "gwenview", "gwenview /opt/red.ppm"),
    ("KolourPaint", "kolourpaint", "kolourpaint /opt/red.ppm"), ("MyPaint", "mypaint", "mypaint"),
    ("Tux Paint", "tuxpaint", "tuxpaint --windowed"), ("Scribus", "scribus", "scribus"),
    ("Dia", "dia", "dia"), ("FreeCAD", "freecad", "freecad"), ("OpenSCAD", "openscad", "openscad"),
    ("Fritzing", "fritzing", "fritzing"), ("QGIS", "qgis", "qgis"), ("Marble", "marble", "marble"),
    ("Stellarium", "stellarium", "stellarium"),
    # Office and mail
    ("LibreOffice Impress", "libreoffice-impress libreoffice-gtk3", "libreoffice --impress"),
    ("LibreOffice Draw", "libreoffice-draw libreoffice-gtk3", "libreoffice --draw"),
    ("Okular", "okular", "okular /opt/page.pdf"), ("calibre", "calibre", "calibre"),
    ("Xournal++", "xournalpp", "xournalpp"), ("GnuCash", "gnucash", "gnucash"),
    ("HomeBank", "homebank", "homebank"), ("Zim", "zim", "zim"), ("CherryTree", "cherrytree", "cherrytree"),
    ("TeXstudio", "texstudio", "texstudio"), ("Evolution", "evolution", "evolution"),
    ("Claws Mail", "claws-mail", "claws-mail"),
    # Internet
    ("Chromium", "chromium", "chromium"), ("GNOME Web", "epiphany-browser", "epiphany-browser"),
    ("Falkon", "falkon", "falkon"), ("Transmission", "transmission-gtk", "transmission-gtk"),
    ("qBittorrent", "qbittorrent", "qbittorrent"), ("Remmina", "remmina", "remmina"),
    ("HexChat", "hexchat", "hexchat"), ("Pidgin", "pidgin", "pidgin"),
    ("Wireshark", "wireshark", "wireshark"), ("KeePassXC", "keepassxc", "keepassxc"),
    # Development and science
    ("Kate", "kate", "kate /opt/note.txt"), ("GVim", "vim-gtk3", "gvim -f /opt/note.txt"),
    ("Emacs", "emacs-gtk", "emacs /opt/note.txt"), ("Code::Blocks", "codeblocks", "codeblocks"),
    ("Qt Creator", "qtcreator", "qtcreator"), ("IDLE", "idle", "idle"), ("Spyder", "spyder", "spyder"),
    ("Arduino", "arduino", "arduino"), ("jEdit", "jedit", "jedit"), ("GNU Octave", "octave", "octave --gui"),
    ("wxMaxima", "wxmaxima", "wxmaxima"), ("CuteCom", "cutecom", "cutecom"),
    # Desktop tools
    ("Konsole", "konsole", "konsole"), ("Dolphin", "dolphin", "dolphin"), ("Ark", "ark", "ark"),
    ("GNOME Calculator", "gnome-calculator", "gnome-calculator"),
    ("GNOME Text Editor", "gnome-text-editor", "gnome-text-editor /opt/note.txt"),
    ("GNOME System Monitor", "gnome-system-monitor", "gnome-system-monitor"),
    ("Disk Usage Analyzer", "baobab", "baobab"),
    # Games
    ("GCompris", "gcompris-qt", "gcompris-qt --window"), ("SuperTuxKart", "supertuxkart", "supertuxkart --windowed"),
    ("OpenTTD", "openttd", "openttd"), ("Battle for Wesnoth", "wesnoth", "wesnoth"),
    ("Neverball", "neverball", "neverball"), ("Pingus", "pingus", "pingus"),
    ("ScummVM", "scummvm", "scummvm"), ("DOSBox", "dosbox", "dosbox"), ("GNOME Chess", "gnome-chess", "gnome-chess"),
    # Demanding: many threads, much memory, OpenGL, JIT compilers or low latency
    ("KDevelop", "kdevelop", "kdevelop"), ("GNOME Builder", "gnome-builder", "gnome-builder"),
    ("Lazarus", "lazarus-ide", "startlazarus-2.2.6"), ("ParaView", "paraview", "paraview"),
    ("PrusaSlicer", "prusa-slicer", "prusa-slicer"), ("Cura", "cura", "cura"),
    ("MeshLab", "meshlab", "meshlab"), ("CloudCompare", "cloudcompare", "CloudCompare"),
    ("SolveSpace", "solvespace", "solvespace"), ("LibreCAD", "librecad", "librecad"),
    ("Ardour", "ardour", "ardour"), ("Rosegarden", "rosegarden", "rosegarden"),
    ("Qtractor", "qtractor", "qtractor"), ("Mixxx", "mixxx", "mixxx"), ("Guitarix", "guitarix", "guitarix"),
    ("SuperCollider", "supercollider-ide", "scide"), ("Synfig Studio", "synfigstudio", "synfigstudio"),
    ("Hugin", "hugin", "hugin"), ("Siril", "siril", "siril"), ("KStars", "kstars", "kstars"),
    ("Scilab", "scilab", "scilab"), ("GeoGebra", "geogebra", "geogebra"), ("LabPlot", "labplot", "labplot2"),
    ("JOSM", "josm", "josm"), ("Freeplane", "freeplane", "freeplane"), ("LyX", "lyx", "lyx"),
    ("Telegram", "telegram-desktop", "telegram-desktop"), ("Virtual Machine Manager", "virt-manager", "virt-manager --no-fork"),
    ("QEMU", "qemu-system-x86 qemu-system-gui", "qemu-system-x86_64 -display gtk -m 256"),
    ("Dolphin Emulator", "dolphin-emu", "dolphin-emu"), ("MAME", "mame", "mame -window"),
    ("FlightGear", "flightgear", "fgfs --launcher"), ("0 A.D.", "0ad", "0ad -conf=windowed:true"),
    ("SuperTux", "supertux", "supertux2 --window"), ("Hedgewars", "hedgewars", "hedgewars"),
    ("Widelands", "widelands", "widelands --fullscreen=false"), ("Freeciv", "freeciv-client-gtk3", "freeciv-gtk3.22"),
]
# These show a splash screen first. Wait for another window after it.
SPLASH = {"GIMP", "Krita", "Audacity", "Kdenlive", "LibreOffice Writer", "LibreOffice Calc",
          "LibreOffice Impress", "LibreOffice Draw", "Scribus", "FreeCAD", "QGIS",
          "Hydrogen", "Stellarium"}
# Crashes that the same Debian package also shows on Linux. The plug-in helper of
# Audacity 3.2.4 faults while it ends; the editor itself must not crash.
UPSTREAM_CRASHES = {"Audacity": 1}
# A terminal or an empty viewer that is black by design.
DARK = {"Sakura", "Zathura", "mpv"}
CRASH = b"Thread Crash Report ---"


def page():
    """A PDF with one page and a red square."""
    draw = b"1 0 0 rg 50 50 100 100 re f"
    pdf, offsets = b"%PDF-1.4\n", []
    for number, body in enumerate((
            b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R>>",
            b"<</Length %d>>stream\n%s\nendstream" % (len(draw), draw)), 1):
        offsets.append(len(pdf))
        pdf += b"%d 0 obj%s endobj\n" % (number, body)
    xref = b"".join(b"%010d 00000 n \n" % offset for offset in offsets)
    return pdf + (b"xref\n0 5\n0000000000 65535 f \n" + xref
                  + b"trailer<</Size 5/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % len(pdf))


def tail(guest, start):
    with guest.log.open("rb") as log:
        log.seek(start)
        return log.read()


def finished(guest, start):
    found = re.search(guest.done.replace(b"code=0 ", rb"code=(\d+) "), tail(guest, start))
    return int(found[1]) if found else None


def launch(guest, command):
    """Type a command. Return the log position before it, once it has started."""
    start = guest.log.stat().st_size
    guest.enter(command)
    deadline = time.monotonic() + 20
    while b"spawn: '/System/bin/lxe' " not in tail(guest, start):
        if time.monotonic() > deadline:
            guest.screenshot("stuck")
            raise RuntimeError("the terminal no longer starts commands: " + command)
        time.sleep(.2)
    return start


def install(guest, group):
    packages = sorted({p for app in group for p in app[1].split()})
    began = time.monotonic()
    start = launch(guest, "lxe apt install -y " + " ".join(packages))
    while (status := finished(guest, start)) is None:
        check(time.monotonic() - began < 1800, "APT timed out")
        time.sleep(1)
    print(f"APT status {status} after {time.monotonic() - began:.0f}s: {' '.join(packages)}", flush=True)
    return status == 0


def mostly_black(guest):
    """Whether an application has drawn nothing yet into a large window."""
    path = guest.log.with_name("black.ppm")
    guest.send(f'screendump "{path}"')
    pixels = path.read_bytes().partition(b"\n255\n")[2]
    path.unlink()
    points = [pixels[at:at + 3] for at in range(0, len(pixels), 3 * 97)]
    return points.count(bytes(3)) > len(points) / 2


def try_app(guest, app, settle, timeout):
    name, _, command = app
    result = dict(name=name, window=None, crashes=0, exit=None, note="")
    black = False
    began = time.monotonic()
    start = launch(guest, "lxe gui --user " + command)
    while time.monotonic() - began < timeout:
        data = tail(guest, start)
        launcher = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+)", data)
        windows = re.findall(rb"first_present tid=" + launcher[1] + rb" win=\d+ size=(\d+x\d+)",
                             data) if launcher else []
        # lxegui announces a longer wait for the runtime service itself.
        windows = [size for size in windows if size != b"396x120"]
        if len(windows) > (name in SPLASH) or finished(guest, start) is not None:
            break
        time.sleep(.5)
    if len(windows) > (name in SPLASH):
        result["window"] = windows[-1].decode()
        result["seconds"] = round(time.monotonic() - began)
        time.sleep(settle)
        while name not in DARK and mostly_black(guest) and time.monotonic() - began < timeout:
            time.sleep(1)
        black = name not in DARK and mostly_black(guest)
    slug = re.sub(r"\W+", "-", name.lower()).strip("-")
    guest.screenshot(slug)
    result["exit"] = finished(guest, start)
    if result["exit"] is not None:
        result["note"] = "ended by itself"
    else:
        for key in ("alt-f4", "ctrl-q", "ctrl-c"):
            guest.key(key)
            deadline = time.monotonic() + 6
            while result["exit"] is None and time.monotonic() < deadline:
                time.sleep(.3)
                result["exit"] = finished(guest, start)
            if result["exit"] is not None:
                result["note"] = "closed with " + key
                break
        else:
            result["note"] = "did not close"
            guest.open_terminal()
            guest.enter("killall lxegui")  # An open application blocks APT.
            time.sleep(4)
    if black:
        result["note"] += ", window stayed black"
    result["crashes"] = tail(guest, start).count(CRASH)
    result["ok"] = (bool(result["window"]) and not black and result["crashes"] <= UPSTREAM_CRASHES.get(name, 0)
                    and not result["note"].startswith("ended by itself"))
    time.sleep(1)
    return result


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=Path("build/common-base/current"))
    cli.add_argument("--shard", default="1/1", help="part/parts, for example 1/2")
    cli.add_argument("--only", action="append", default=[], help="application name, repeatable")
    cli.add_argument("--start", default=APPS[0][0], help="first application of the list to check")
    cli.add_argument("--memory", type=int, default=4096, help="guest RAM in MiB")
    cli.add_argument("--group", type=int, default=8, help="applications per APT call")
    cli.add_argument("--settle", type=float, default=6, help="seconds to watch an open window")
    cli.add_argument("--timeout", type=float, default=60, help="seconds to wait for a window")
    cli.add_argument("--hold", type=float, default=0,
                     help="seconds to keep the guest for debugging after an error")
    args = cli.parse_args()
    part, parts = map(int, args.shard.split("/"))
    check(1 <= part <= parts, "invalid shard")
    unknown = set(args.only) - {app[0] for app in APPS}
    check(not unknown, f"unknown applications: {unknown}")
    first = next(i for i, app in enumerate(APPS) if app[0] == args.start)
    apps = [app for app in APPS[first:] if not args.only or app[0] in args.only][part - 1::parts]
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)

    def adjust(cmd):
        cmd[cmd.index("-m") + 1] = str(args.memory)
        return cmd
    args.adjust_qemu = adjust
    from common_base import overlay
    disk = args.output / "guest.qcow2"
    results = []
    with tempfile.TemporaryDirectory() as work:
        opt = Path(work)
        pictures(opt)
        (opt / "note.txt").write_text("sample\n")
        (opt / "page.pdf").write_bytes(page())
        rootfs = "/System/var/lxe/rootfs/opt/"
        overlay(args.base, disk, [(opt / f, rootfs + f) for f in ("red.ppm", "note.txt", "page.pdf")])
    with boot(args, disk, install=True, fresh=True) as guest:
        try:
            for first in range(0, len(apps), args.group):
                group = apps[first:first + args.group]
                if not install(guest, group):
                    print("Installing the applications of this group one by one", flush=True)
                    usable = []
                    for app in group:
                        if install(guest, [app]):
                            usable.append(app)
                        else:
                            results.append(dict(name=app[0], ok=False, note="not installed"))
                            print("FAIL", json.dumps(results[-1]), flush=True)
                    group = usable
                time.sleep(1)
                for app in group:
                    result = try_app(guest, app, args.settle, args.timeout)
                    results.append(result)
                    print("PASS" if result["ok"] else "FAIL", json.dumps(result), flush=True)
                    (args.output / "results.json").write_text(json.dumps(results, indent=1) + "\n")
        except Exception as error:
            print("Error:", error, flush=True)
            time.sleep(args.hold)
            raise
    failed = [r["name"] for r in results if not r["ok"]]
    print(f"{len(results) - len(failed)} of {len(results)} applications passed", *failed, sep="\n  ")
    return bool(failed)


if __name__ == "__main__":
    sys.exit(main())
