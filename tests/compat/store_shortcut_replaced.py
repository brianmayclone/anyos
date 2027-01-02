"""Replace a synthetic Windows launcher while its Store detail page is open.

Run offline on a clean English 1024x768 guest with --nvme. Only metadata
inside the disposable guest overlay is changed.
"""
import re
import time

from PIL import Image

from run import check
from store_keyboard import launch
from store_versions import run_guest


def fixture(work):
    files = []
    for name, leaf in (("AaaFirst", "Info.conf"), ("AaaSecond", "next")):
        conf = work / leaf
        conf.write_text(
            f"id=org.wxe.{name}-lnk\nname={name}\nexec=Launch\ncategory=Utilities\n"
            f"wxe_link=ProgramData/Microsoft/Windows/Start Menu/Programs/{name}.lnk\n"
        )
        files.append((conf, f"/Applications/Probe.app/{leaf}"))
    return files


def exercise(guest, mouse):
    def page(label, click=None):
        if click:
            mouse(click, "left-down", "left-up", (950, 725))
        time.sleep(1)
        guest.screenshot(label)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{label}.png")) as image:
            return image.convert("RGB")

    launch(guest, True)
    listing = page("installed", (110, 222))
    first = page("first", (340, 210))
    guest.open_terminal()
    guest.enter("sudo mv /Applications/Probe.app/next /Applications/Probe.app/Info.conf")
    time.sleep(1)
    guest.key("ret")
    spawn = rb"spawn: '/System/bin/mv' -> T(\d+) "
    tid = re.search(spawn, guest.wait(spawn, 15))[1]
    guest.wait(rb"exit: tid=" + tid + rb" parent=\d+ code=0 ", 15)
    time.sleep(1)
    guest.key("alt-f4")
    time.sleep(3)
    returned = page("returned")
    updated = page("updated", (110, 222))
    row = (305, 185, 470, 214)
    header = (243, 88, 920, 258)
    check(returned.crop(header) == updated.crop(header), "replaced shortcut still open")
    check(updated.crop(row) != listing.crop(row), "old launcher still listed")
    second = page("second", (340, 210))
    title = (360, 115, 565, 160)
    check(second.crop(title) != first.crop(title), "old title after replacement")
    print("PASS replaced launcher closed and new details opened")


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
