#!/usr/bin/env python3
"""Use the Finder, Surf, Studio, Settings and the terminal of the ARM64 desktop.

Each app has to do something whose result the test can check. Then the desktop
restarts, and files and settings have to be there again. The image needs all
programs: scripts/arm64/build-image.sh --all
"""
import argparse
from collections import Counter
import importlib.util
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
spec = importlib.util.spec_from_file_location("image", HERE.parent / "wxe-arm64/image.py")
image = importlib.util.module_from_spec(spec)
spec.loader.exec_module(image)

FOLDER = "/System/var/apptest"
# Only a script gives the page this colour.
PAGE = b"""<!doctype html><title>Test page</title><body style="background:#ffffff">
<script>
let sum = 0; for (let i = 1; i <= 100; i++) sum += i;
if (sum === 5050) document.body.style.background = "#0b6e4f";
</script></body>"""
GREEN = bytes((0x0b, 0x6e, 0x4f))


def same(one, two):
    """The part of the pixels that differ by no more than a little."""
    alike = sum(max(abs(a - b) for a, b in zip(one[i:i + 3], two[i:i + 3])) < 24 for i in range(0, len(one), 3))
    return alike / (len(one) // 3)


class Desktop:
    def __init__(self, guest, work, shots):
        self.guest, self.work, self.shots = guest, work, shots

    def edge(self):
        """The middle of the left screen edge, where the Dock can be."""
        file = self.work / "screen.ppm"
        file.unlink(missing_ok=True)
        self.guest.send(f'screendump "{file}"')
        time.sleep(1)
        _, size, _, body = file.read_bytes().split(b"\n", 3)
        width, height = map(int, size.split())
        return b"".join(body[(y * width + 4) * 3:(y * width + 74) * 3] for y in range(height // 3, height * 2 // 3))

    def picture(self, name=None):
        if name and self.shots:
            self.guest.send(f'screendump "{self.shots / name}.png" -f png')
            time.sleep(.5)
        file = self.work / "screen.ppm"
        file.unlink(missing_ok=True)
        self.guest.send(f'screendump "{file}"')
        time.sleep(1)
        body = file.read_bytes().split(b"\n", 3)[3]
        return Counter(body[i:i + 3] for i in range(0, len(body), 3))

    def open(self, what, wait=8):
        self.guest.command("open " + what)
        time.sleep(wait)

    def mouse(self, x, y):
        """Click there. The mouse only knows steps, so start in the corner."""
        for _ in range(12):
            self.guest.send("mouse_move -200 -200")
        time.sleep(.3)
        while x or y:
            dx, dy = min(x, 20), min(y, 20)
            self.guest.send(f"mouse_move {dx} {dy}")
            time.sleep(.03)
            x, y = x - dx, y - dy
        self.guest.send("mouse_button 1")
        time.sleep(.1)
        self.guest.send("mouse_button 0")
        time.sleep(1)

    def close(self):
        self.guest.key("alt-f4")
        time.sleep(1.5)


def terminal(desk):
    desk.guest.command("mkdir box")
    desk.guest.command("cp " + FOLDER + "/page.html box/page.html")
    out = desk.guest.command("cat box/page.html")
    desk.picture("terminal")
    if b"panicked" in out:
        raise RuntimeError("the terminal ended a program")


def finder(desk):
    guest = desk.guest
    for name in ("bbb", "ccc"):
        guest.enter(f"echo {name} > box/{name}")
        time.sleep(.5)
    desk.open("box", 5)
    desk.picture("finder")
    guest.key("c")
    time.sleep(1)
    guest.key("f2")
    time.sleep(1)
    guest.key("ctrl-a")
    guest.enter("aaa")
    time.sleep(2)
    desk.picture("finder-renamed")
    guest.open_terminal()
    guest.command("cat box/aaa")
    guest.command("cat box/ccc", expected_status=1)


def surf(desk):
    desk.open("box/page.html", 15)
    count = desk.picture("surf")[GREEN]
    if count < 100_000:
        raise RuntimeError(f"only {count} pixels show the page")
    desk.close()


def studio(desk):
    guest = desk.guest
    guest.open_terminal()
    guest.enter("echo old > box/note.txt")
    time.sleep(.5)
    guest.command("cp " + FOLDER + "/note.rs box/note.rs")
    desk.open("box/note.rs", 15)
    desk.picture("studio")
    guest.key("ctrl-end")
    guest.text("changed")
    guest.key("ctrl-s")
    time.sleep(2)
    desk.picture("studio-typed")
    guest.open_terminal()
    guest.command("grep changed box/note.rs")


def settings(desk):
    desk.open("Settings", 8)
    desk.picture("settings")
    before = desk.edge()
    desk.mouse(227, 377)  # Dock
    time.sleep(1)
    desk.mouse(947, 222)  # Screen edge: left
    time.sleep(2)
    desk.picture("settings-dock")
    if same(before, desk.edge()) > .5:
        raise RuntimeError("the Dock did not move to the left")


STEPS = (terminal, finder, surf, studio, settings)


def restart(desk):
    """Through the menu of the desktop. QEMU ends instead of starting again."""
    desk.mouse(18, 12)
    desk.mouse(43, 253)
    desk.guest.process.wait(timeout=60)
    if b"kernel: rebooting via PSCI" not in desk.guest.log.read_bytes():
        raise RuntimeError("the computer did not restart")


def after_restart(guest, work, shots, plain):
    image.sign_in(guest, again=True)
    desk = Desktop(guest, work, shots)
    desk.picture("restarted")
    guest.command("cat box/aaa")
    guest.command("grep changed box/note.rs")
    if same(plain, desk.edge()) > .5:
        raise RuntimeError("the Dock is not on the left any more")
    print("PASS files and settings after a restart", flush=True)


def run(guest, work, shots, wanted, edges):
    image.sign_in(guest)
    guest.command("ls")
    desk = Desktop(guest, work, shots)
    edges.append(desk.edge())
    failed = []
    for step in STEPS:
        if wanted and step.__name__ not in wanted and step is not terminal:
            continue
        try:
            step(desk)
            print("PASS", step.__name__, flush=True)
        except (RuntimeError, TimeoutError) as error:
            failed.append(step.__name__)
            print("FAIL", step.__name__, error, flush=True)
            desk.picture(step.__name__ + "-failed")
            guest.open_terminal()
    if failed:
        raise RuntimeError("failed: " + ", ".join(failed))
    if not wanted:
        restart(desk)


if __name__ == "__main__":
    build = Path("build/arm64")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kernel", type=Path, default=build / "kernel.elf")
    parser.add_argument("--image", type=Path, default=build / "anyos-all.img")
    parser.add_argument("--mkimage", type=Path, default=build / "tools/mkimage")
    parser.add_argument("--cpu", default="cortex-a72")
    parser.add_argument("--log", type=Path, help="keep the serial log here")
    parser.add_argument("--screenshots", type=Path)
    parser.add_argument("steps", nargs="*", choices=[[], *(s.__name__ for s in STEPS)])
    options = parser.parse_args()
    shots = options.screenshots and options.screenshots.resolve()
    if shots:
        shots.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="apps-arm64-") as tmp:
        work = Path(tmp)
        folder = work / ("add" + FOLDER)
        folder.mkdir(parents=True)
        (folder / "page.html").write_bytes(PAGE)
        (folder / "note.rs").write_text("fn main() {}\n")
        shutil.copyfile(options.image, work / "test.img")
        size = (work / "test.img").stat().st_size // (1024 * 1024)
        subprocess.run([options.mkimage.resolve(), "--arm64", "--image-size", str(size), "--sysroot", "add",
                        "--output", "test.img"], cwd=work, check=True, stdout=subprocess.DEVNULL)
        edges = []
        try:
            image.check(work, options.kernel, lambda guest: run(guest, work, shots, options.steps, edges),
                        cpu=options.cpu, keep=True)
            if not options.steps:
                image.check(work, options.kernel, lambda guest: after_restart(guest, work, shots, edges[0]),
                            cpu=options.cpu, keep=True)
        finally:
            if options.log:
                shutil.copyfile(work / "serial", options.log)
