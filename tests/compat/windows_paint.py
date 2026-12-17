"""MiniPaint 2.2 round trip on the standard 1024x768 guest desktop."""
import re

from PIL import Image, ImageChops
from qmp_mouse import pointer
from run import check


def exercise(guest, qmp_path, launch, close_window):
    """Drive the existing Win32 program and compare the actual canvas area."""
    capture = launch(guest, "minipaint")

    def snapshot(tag, keys=()):
        capture(tag, keys)
        with Image.open(guest.log.with_name(f"minipaint-{tag}.png")) as screen:
            check(screen.size == (1024, 768), "expected standard anyOS screen")
            return screen.crop((9, 231, 999, 645)).convert("RGB")

    with pointer(guest, qmp_path) as mouse:
        mouse((0, 0))
        initial = snapshot("initial")
        check(initial.getextrema() == ((255, 255),) * 3, "expected blank white canvas")
        mouse((200, 330), "down", (240, 380), (310, 340), (380, 400), (450, 350), "up", (0, 0))
        black = snapshot("stroke")
        delta = ImageChops.difference(initial, black).getbbox()
        check(delta and delta[2] - delta[0] > 240 and delta[3] - delta[1] > 65
              and black.convert("L").histogram()[0] > 300, "no continuous dark brush stroke")
        # The guest uses a German keyboard layout.
        check(snapshot("undo", ["ctrl-y"]) == initial, "Ctrl+Z failed to restore blank canvas")
        check(snapshot("redo", ["ctrl-z"]) == black, "Ctrl+Y failed to restore the stroke")
        mouse((640, 103), "down", "up", (300, 340), "down", (340, 340), (380, 460),
              (300, 440), "up", (0, 0))
        final = snapshot("red")
        check(dict((color, n) for n, color in final.getcolors(1 << 20)).get((255, 0, 0), 0) > 250,
              "no red brush stroke after choosing the palette color")
    capture("save", ["ctrl-s"])
    guest.enter("zzz.bmp")
    saved = snapshot("saved")
    check(final == saved, "saving changed the canvas")
    check(re.search(rb"\[exfat-commit\] path=/zzz.bmp size=1238070 .*durable=true",
                    guest.log.read_bytes()), "missing 992x416x24 BMP write")
    close_window(guest)
    capture = launch(guest, "minipaint")
    check(snapshot("restart") == initial, "new process did not start blank")
    capture("open", ["ctrl-o"])
    capture("file", ["down"] * 32)
    check(snapshot("reopened", ["ret"]) == final, "new process loaded different BMP pixels")
    close_window(guest)
    print("PASS MiniPaint two colors, undo/redo, BMP save and pixel-exact reopen", flush=True)
