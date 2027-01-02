#!/usr/bin/env python3
"""Pictures of anyPresenter in the stock image: templates, editor, show, saving.

python3 tests/graphics/presenter.py --image build/anyos-uefi.img
"""
import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def large(args):
    """Keys only, because the mouse of the helper knows the stock size."""
    with desktop(args, vga="none", extra_devices=["virtio-vga,xres=1920,yres=1080"]) as (guest, _):
        begin(guest)
        for name, keys in (("templates", []), ("night", ["right", "ret"]), ("title", ["tab", "ret"])):
            for key in keys:
                guest.key(key)
            time.sleep(5 if name == "templates" else 1.5)
            guest.screenshot("large-" + name)
        guest.text("Quartalsbericht")
        guest.key("esc")
        guest.key("esc")
        guest.key("ctrl-m")
        time.sleep(1)
        guest.screenshot("large-second")
        guest.key("f5")
        time.sleep(3)
        guest.screenshot("large-show")
        guest.key("esc")
        time.sleep(1)
        guest.key("ctrl-q")
        time.sleep(1)
        guest.screenshot("large-unsaved")


def begin(guest):
    guest.enter("open /Applications/anyPresenter.app")
    guest.wait(rb"\[permdialog\] entering event loop", 30)
    guest.allow()


def words(args):
    """Light, for an image whose desktop has another language: do long words fit?"""
    with desktop(args) as (guest, mouse):
        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot("words-" + name)

        mouse.drag(590, 58)
        mouse.drag(430, 430)
        guest.enter("open /Applications/Settings.app")
        guest.wait(rb"first_present tid=\d+ win=\d+ size=960x626", 15)
        mouse.drag(100, 242)
        mouse.drag(914, 596)
        shot("settings")
        guest.key("alt-f4")
        time.sleep(1)
        guest.open_terminal()
        begin(guest)
        shot("templates", 5)
        guest.key("esc")
        shot("editor")
        mouse.drag(905, 165)
        shot("slide-panel")
        mouse.drag(783, 165)
        guest.key("tab")
        mouse.drag(472, 347)
        shot("title")
        for number, x in enumerate((160, 215, 275, 330, 385, 445, 520, 600)):
            mouse.drag(x, 12)
            shot(f"menu-{number}", .4)
            guest.key("esc")
        guest.text("Neue Wege")
        guest.key("ctrl-s")
        shot("save", 2)
        guest.key("esc")
        guest.key("ctrl-q")
        shot("unsaved")


def files(args):
    """A picture on the slide, the PDF file as anyPage shows it, and the print dialog."""
    with desktop(args) as (guest, mouse):
        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot("files-" + name)

        mouse.drag(590, 58)
        mouse.drag(430, 430)
        guest.enter(f"cp {args.picture} /Users/root/Desktop/picture{Path(args.picture).suffix}")
        time.sleep(1)
        begin(guest)
        time.sleep(5)
        guest.key("esc")
        time.sleep(1)
        guest.key("tab")
        guest.key("ret")
        guest.text("Bild und Text")
        guest.key("esc")
        guest.key("esc")
        mouse.drag(402, 117)
        time.sleep(2)
        mouse.drag(385, 266)
        shot("choose")
        guest.key("ret")
        shot("picture", 3)
        guest.key("ctrl-p")
        shot("print", 4)
        guest.key("esc")
        time.sleep(1)

        def export():
            mouse.drag(160, 12)
            time.sleep(.5)
            mouse.drag(200, 157)
            time.sleep(2)

        # A name of a presentation is refused, and nothing is written.
        export()
        guest.text("Bericht.pptx")
        guest.key("ret")
        shot("refused", 2)
        guest.key("ret")
        time.sleep(1)
        export()
        shot("export", 0)
        guest.key("ret")
        time.sleep(3)
        guest.open_terminal()
        guest.enter("ls -l /Users/root/Desktop")
        shot("list", 2)
        guest.enter("open /Users/root/Desktop/Untitled.pdf")
        try:
            guest.wait(rb"\[permdialog\] entering event loop", 8)
            guest.allow()
        except TimeoutError:
            pass
        shot("pdf", 6)


def moves(args):
    """The panel for transitions, and single steps of one in the show."""
    with desktop(args) as (guest, mouse):
        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot("moves-" + name)

        mouse.drag(590, 58)
        mouse.drag(430, 430)
        begin(guest)
        time.sleep(5)
        guest.key("right")
        guest.key("ret")
        time.sleep(1)
        guest.key("ctrl-m")
        mouse.drag(905, 165)
        shot("panel")
        mouse.drag(845, 482)
        shot("effects")
        for _ in range(3):
            guest.key("down")
        guest.key("ret")
        # Long enough for a picture of every second.
        mouse.drag(890, 557)
        guest.key("ctrl-a")
        guest.text("6")
        guest.key("ret")
        shot("chosen")
        guest.key("f5")
        shot("first", 3)
        guest.key("right")
        for number in range(6):
            shot(f"step-{number}", 0)
        shot("second", 2)
        guest.key("esc")
        shot("back")


def builds(args):
    """A shape that flies in, with the settings of its animation."""
    with desktop(args) as (guest, mouse):
        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot("builds-" + name)

        mouse.drag(590, 58)
        mouse.drag(430, 430)
        begin(guest)
        time.sleep(5)
        guest.key("esc")
        mouse.drag(366, 117)
        time.sleep(.6)
        guest.key("down")
        guest.key("ret")
        time.sleep(1)
        for _ in range(15):
            mouse.drag(770, 500, button="wheel-down")
        shot("panel")
        mouse.drag(845, 577)
        for _ in range(3):
            guest.key("down")
        guest.key("ret")
        shot("fly")
        for _ in range(8):
            mouse.drag(770, 300, button="wheel-down")
        # Long enough for several pictures.
        mouse.drag(890, 541)
        guest.key("ctrl-a")
        guest.text("6")
        guest.key("ret")
        shot("settings")
        guest.key("f5")
        shot("before", 3)
        guest.key("right")
        for number in range(5):
            shot(f"step-{number}", .5)
        shot("after", 3)
        guest.key("left")
        shot("taken-back", 1.5)
        guest.key("esc")
        # Without "With a click" the slide stays, its shape still comes with one.
        time.sleep(1)
        mouse.drag(905, 165)
        time.sleep(1)
        mouse.drag(946, 627)
        shot("locked")
        guest.key("f5")
        time.sleep(3)
        mouse.drag(500, 600)
        shot("locked-step", .5)
        shot("locked-after", 6)
        mouse.drag(500, 600)
        shot("locked-stays", 2)
        mouse.drag(500, 600, button="wheel-down")
        shot("locked-wheel", 2)
        guest.key("esc")
        # A second slide with a transition. Both have to be there again after saving.
        time.sleep(1)
        guest.key("ctrl-m")
        mouse.drag(905, 165)
        time.sleep(1)
        mouse.drag(845, 482)
        time.sleep(1)
        for _ in range(3):
            guest.key("down")
        guest.key("ret")
        mouse.drag(890, 557)
        guest.key("ctrl-a")
        guest.text("6")
        guest.key("ret")
        shot("transition")
        guest.key("ctrl-s")
        time.sleep(2)
        guest.key("ret")
        shot("saved", 3)
        guest.key("ctrl-q")
        time.sleep(2)
        guest.open_terminal()
        guest.enter("open /Users/root/Desktop/Untitled.pptx")
        shot("opened", 6)
        guest.key("f5")
        shot("again-before", 3)
        guest.key("right")
        for number in range(3):
            shot(f"again-step-{number}", .5)
        shot("again-after", 5)
        guest.key("right")
        for number in range(3):
            shot(f"again-transition-{number}", .5)
        shot("again-second", 5)
        guest.key("esc")


def speaker(args):
    """The view for the speaker on a single display."""
    with desktop(args) as (guest, mouse):
        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot("speaker-" + name)

        mouse.drag(590, 58)
        mouse.drag(430, 430)
        begin(guest)
        time.sleep(5)
        guest.key("right")
        guest.key("ret")
        time.sleep(1)
        guest.key("tab")
        guest.key("ret")
        guest.text("Neue Wege")
        guest.key("esc")
        guest.key("esc")
        mouse.drag(470, 620)
        guest.text("Kurz begruessen, dann die drei Punkte nennen und am Ende Zeit fuer Fragen lassen, mindestens zehn Minuten")
        shot("notes")
        mouse.drag(600, 490)
        guest.key("ctrl-m")
        time.sleep(1)
        guest.key("home")
        mouse.drag(140, 196)
        guest.key("alt-f5")
        shot("first", 3)
        mouse.drag(800, 600)
        guest.key("right")
        shot("second", 2)
        guest.key("right")
        shot("end")
        guest.key("esc")
        shot("back")


def two(args, run):
    """Calls `run` with the address of a bus that can switch on displays."""
    with tempfile.TemporaryDirectory() as work:
        address = f"unix:path={work}/bus"
        with subprocess.Popen(["dbus-daemon", "--session", "--nofork", f"--address={address}"]) as bus:
            try:
                time.sleep(1)
                run(args, address)
            finally:
                bus.terminate()


def beside(args, address):
    """Slides on a second display, the view for the speaker on the first, with keys and a click."""
    card = "virtio-vga,id=video,max_outputs=2,xres=1024,yres=768"
    # Only a mouse that tells distances reaches the second display.
    with desktop(args, vga="none", extra_devices=[card], display=f"dbus,addr={address}", login=False, relative=True) as (guest, _):
        switch_on(address)
        guest.login(False)

        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot("two-" + name)
            path = args.output.resolve() / f"guest-two-{name}-second.png"
            guest.send(f'screendump "{path}" -f png video 1')

        shot("desktop")
        begin(guest)
        time.sleep(5)
        for key in ("right", "ret", "tab", "ret"):
            guest.key(key)
            time.sleep(.7)
        guest.text("Zwei Bildschirme")
        guest.key("esc")
        guest.key("esc")
        guest.key("ctrl-m")
        time.sleep(1)
        guest.key("f5")
        shot("show", 3)
        guest.key("right")
        shot("next", 2)
        guest.key("b")
        shot("black")
        guest.key("b")
        guest.key("left")
        shot("before-click", 2)

        def click(*moves):
            for dx, dy in moves:
                guest.send(f"mouse_move {dx} {dy}")
                time.sleep(.03)
            for state in (1, 0):
                guest.send(f"mouse_button {state}")
                time.sleep(.15)

        # From the upper left corner onto the picture of the slide.
        click(*[(-100, -100)] * 20, *[(20, 20)] * 10)
        shot("clicked", 2)
        # A click on the display of the audience does not take the keys from the show.
        guest.key("left")
        time.sleep(1)
        click(*[(100, 0)] * 20)
        shot("audience", 2)
        guest.key("right")
        shot("audience-next", 2)
        guest.key("esc")
        shot("back", 2)


def switch_on(address):
    """Nobody looks at the displays of this machine, so they are off at first."""
    for number, size in enumerate((("1024", "768"), ("1920", "1080"))):
        subprocess.run(["busctl", f"--address={address}", "call", "org.qemu", f"/org/qemu/Display1/Console_{number}",
                        "org.qemu.Display1.Console", "SetUIInfo", "qqiiuu", "300", "225", "0", "0", *size], check=True)


def pace(args, address):
    """How many pictures of a transition two cores manage in Full HD. The log has the numbers."""
    card = "virtio-vga,id=video,max_outputs=2,xres=1024,yres=768"
    with desktop(args, vga="none", extra_devices=[card], display=f"dbus,addr={address}", login=False, cores=2) as (guest, mouse):
        switch_on(address)
        guest.login(False)
        begin(guest)
        time.sleep(5)
        guest.key("right")
        guest.key("ret")
        time.sleep(1)
        guest.key("ctrl-m")
        mouse.drag(905, 165)
        # From no transition to fading, then to growing, which are the slowest.
        for name, down in (("fade", 1), ("grow", 6)):
            mouse.drag(845, 482)
            time.sleep(.6)
            for _ in range(down):
                guest.key("down")
            guest.key("ret")
            time.sleep(1)
            guest.screenshot("pace-" + name)
            guest.key("f5")
            time.sleep(4)
            guest.key("right")
            time.sleep(4)
            guest.key("esc")
            time.sleep(2)
    print("".join(line for line in (args.output / "guest.log").read_text(errors="replace").splitlines(True)
                  if "anypresenter:" in line))


def main():
    parser = argparse.ArgumentParser()
    options(parser, "build/presenter")
    parser.add_argument("--crash", action="store_true", help="end the program hard and restore its copy")
    parser.add_argument("--large", action="store_true", help="a display of 1920x1080, with keys only")
    parser.add_argument("--words", action="store_true", help="the texts of an image in another language, light")
    parser.add_argument("--moves", action="store_true", help="transitions")
    parser.add_argument("--builds", action="store_true", help="animations of shapes")
    parser.add_argument("--speaker", action="store_true", help="the view for the speaker")
    parser.add_argument("--two", action="store_true", help="a second display, needs dbus-daemon and busctl")
    parser.add_argument("--pace", action="store_true", help="measure transitions on two cores, needs the same as --two")
    parser.add_argument("--files", action="store_true", help="insert a picture, print and write a PDF file")
    parser.add_argument("--picture", default="/media/wallpapers/waves.png", help="a picture in the guest")
    args = parser.parse_args()
    if args.moves:
        return moves(args)
    if args.builds:
        return builds(args)
    if args.speaker:
        return speaker(args)
    if args.two:
        return two(args, beside)
    if args.pace:
        return two(args, pace)
    if args.files:
        return files(args)
    if args.large:
        return large(args)
    if args.words:
        return words(args)
    with desktop(args) as (guest, mouse):
        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot(name)

        def start(*path, ask=False):
            guest.enter(" ".join(("open /Applications/anyPresenter.app", *path)))
            if ask:
                guest.wait(rb"\[permdialog\] entering event loop", 30)
                guest.allow()
            found = guest.wait(rb"spawn: '/Applications/anyPresenter\.app(?:/anyPresenter)?' -> T\d+ ", 30)
            return re.search(rb"T(\d+) $", found)[1].decode()

        # Close the invitation of LXE and go back to Terminal.
        mouse.drag(590, 58)
        mouse.drag(430, 430)
        program = start(ask=True)
        shot("01-templates", 5)
        guest.key("esc")
        shot("02-editor")
        guest.key("tab")
        guest.key("ret")
        guest.text("anyOS zeigt Folien")
        shot("03-title")
        guest.key("esc")
        guest.key("esc")
        guest.key("ctrl-m")
        guest.key("tab")
        guest.key("ret")
        guest.text("Drei Punkte")
        guest.key("esc")
        guest.key("tab")
        guest.key("ret")
        for line in ("eins", "zwei", "drei"):
            guest.text(line)
            guest.key("ret")
        shot("04-list")
        guest.key("f5")
        shot("05-show", 3)
        guest.key("spc")
        shot("06-show-next", 2)
        guest.key("spc")
        shot("07-show-end")
        guest.key("esc")
        shot("08-back", 2)
        guest.key("ctrl-s")
        shot("09-save", 2)
        guest.key("esc")
        # The copy is written ten seconds after a change at the latest.
        time.sleep(12)
        if args.crash:
            guest.open_terminal()
            shot("10-terminal", 3)
            guest.enter("ls -l /Users/root/.config/anypresenter/unsaved")
            guest.enter(f"kill {program}")
            shot("11-killed", 2)
            start()
            shot("12-restore", 4)
            guest.key("ret")
            shot("13-restored", 3)
        # Menus, tools and the panel of the slide.
        for name, x in (("file", 160), ("edit", 201), ("insert", 248), ("slide", 299), ("format", 353), ("arrange", 417), ("show", 494), ("view", 560)):
            mouse.drag(x, 12)
            shot(f"20-menu-{name}", .4)
            guest.key("esc")
        mouse.drag(905, 165)
        shot("21-slide-panel")
        mouse.drag(783, 165)
        mouse.drag(366, 117)
        shot("22-shapes", .6)
        guest.key("down")
        guest.key("ret")
        shot("23-shape")
        mouse.drag(472, 347, 60, 50)
        shot("24-moved")
        # The guest has a German keyboard, where Y and Z change places.
        guest.key("ctrl-y")
        shot("25-undone")
        guest.key("ctrl-z")
        # Saving, and opening by the kind of the file, in light colours.
        guest.key("ctrl-s")
        time.sleep(2)
        guest.key("ret")
        shot("30-saved", 3)
        guest.key("ctrl-q")
        time.sleep(2)
        guest.open_terminal()
        guest.enter("open /Applications/Settings.app")
        guest.wait(rb"first_present tid=\d+ win=\d+ size=960x626", 15)
        mouse.drag(100, 242)
        mouse.drag(914, 596)
        shot("31-settings")
        guest.key("alt-f4")
        time.sleep(1)
        guest.open_terminal()
        guest.enter("ls -l /Users/root/Desktop /Users/root/.config/anypresenter/unsaved")
        shot("32-files", 2)
        guest.enter("open /Users/root/Desktop/Untitled.pptx")
        shot("33-opened", 6)
        mouse.drag(472, 347)
        shot("34-chosen")
        guest.key("ctrl-n")
        shot("35-templates", 3)
        guest.key("esc")
        # A second window must not take the copy of the first one, which is still open.
        mouse.drag(472, 347)
        guest.key("delete")
        time.sleep(12)
        guest.open_terminal()
        start()
        shot("36-second-window", 5)


if __name__ == "__main__":
    main()
