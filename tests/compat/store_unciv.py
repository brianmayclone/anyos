#!/usr/bin/env python3
"""Exercise a signed F-Droid game Store profile on a clean English 1024x768 desktop.

The standard user downloads the release from the live F-Droid repository.
Review each screenshot for visual correctness. The default game is Unciv.
"""
from pathlib import Path
import os
import tempfile
import time

os.environ.update(ANYOS_VM_PREVIEW="1", ANYOS_VM_PREVIEW_LABEL="AXE/Unciv")
from PIL import Image

from axe_store import Store
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, socket, game="unciv"):
    with pointer(guest, socket) as mouse:
        store = Store(guest, mouse)
        click = store.click
        store.open()
        packages = {
            "unciv": "com.unciv.app",
            "feudal": "de.sesu8642.feudaltactics",
            "shattered": "com.shatteredpixel.shatteredpixeldungeon",
        }
        store.install(game, packages[game])
        store.launch(120)
        time.sleep(10)
        guest.screenshot("language" if game == "unciv" else "start")

        def frame():
            path = guest.log.with_name("game.ppm")
            try:
                guest.send(f'screendump "{path}"')
                header, _, data = path.read_bytes().partition(b"\n255\n")
                check(header == b"P6\n1024 768" and len(data) == 1024 * 768 * 3,
                      "expected stock English desktop geometry")
                return b"".join(data[(1024*y+332)*3:(1024*y+692)*3] for y in range(54, 694))
            finally:
                path.unlink(missing_ok=True)

        def buttons(name):
            """How much of the four menu buttons on the right is dark blue."""
            with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
                pixels = [image.convert("RGB").getpixel((x, y))
                          for y in (268, 360, 452, 544) for x in range(780, 830)]
            return sum(r < 90 and 60 < g < 130 and b > 110 for r, g, b in pixels) / len(pixels)

        def changed(before, threshold, timeout):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                after = frame()
                if sum(abs(a-b) > 10 for a,b in zip(before, after)) > threshold:
                    return after
                time.sleep(1)
            raise RuntimeError("Game frame did not change after input")

        def sequence(clicks):
            before = frame()
            for x, y, delay, name in clicks:
                click(x, y)
                time.sleep(delay)
                before = changed(before, 8000, 20)
                guest.screenshot(name)

        if game == "feudal":
            sequence([
                (512, 328, 2, "play"),
                (475, 405, 4, "tutorial"),
                (512, 641, 2, "island"),
                (622, 426, 2, "kingdom"),
                (512, 615, 1, "shop"),
                (459, 666, 2, "peasant"),
                (512, 582, 1, "placement"),
                (562, 448, 2, "conquest"),
                (512, 522, 1, "territory"),
                (669, 668, 5, "turn"),
            ])
        elif game == "shattered":
            sequence([
                (510, 602, 4, "heroes"),
                (362, 673, 4, "warrior"),
                (513, 629, 12, "sewers"),
                (510, 487, 10, "dungeon"),
            ])
        else:
            time.sleep(20)
            guest.screenshot("language")
            initial = frame()
            click(512, 414)
            selected = changed(initial, 8000, 15)
            guest.screenshot("french")
            click(512, 218)
            english = changed(selected, 8000, 15)
            guest.screenshot("english")
            click(931, 640)
            time.sleep(10)
            changed(english, 60000, 25)
            guest.screenshot("main")
            check(buttons("main") > .5, "expected the main menu")
            click(340, 314)
            time.sleep(23)
            # The map behind the menu moves by itself, so look for the menu.
            for _ in range(10):
                guest.screenshot("world")
                if buttons("world") < .2:
                    break
                time.sleep(3)
            else:
                check(False, "the game did not leave the main menu")
        store.close(wide=game == "unciv")
        print("PASS signed game, GLES frames, input transitions and activity close")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--game", choices=["unciv", "feudal", "shattered"], default="unciv")
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        socket = str(Path(work) / "qmp")
        with boot(args, args.image.resolve(strict=True), fresh=True, qmp=socket,
                  online=True, standard_user=True) as guest:
            exercise(guest, socket, args.game)
