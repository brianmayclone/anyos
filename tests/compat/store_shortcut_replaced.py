"""Replace a synthetic Windows launcher in Store details and in the Installed list.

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
    for name, leaf in (
        ("AaaFirst", "Info.conf"), ("AaaSecond", "next"),
        ("AaaFirst", "visible-first"), ("AaaSecond", "visible-second"),
        ("AaaFirst", "original"), ("AaaSecond", "again"),
    ):
        conf = work / leaf
        conf.write_text(
            f"id=org.wxe.{name}-lnk\nname={name}\nexec=Launch\ncategory=Utilities\n"
            f"wxe_link=ProgramData/Microsoft/Windows/Start Menu/Programs/{name}.lnk\n"
        )
        files.append((conf, f"/Applications/Probe.app/{leaf}"))
    # WXE normalizes both the space and the hyphen to a hyphen in the ID.
    for leaf, link in (("spaced", "Aaa Second"), ("dashed", "Aaa-Second")):
        conf = work / leaf
        conf.write_text(f"id=org.wxe.Aaa-Second-lnk\nname=AaaSecond\nexec=Launch\nwxe_link={link}.lnk\n")
        files.append((conf, f"/Applications/Probe.app/{leaf}"))
    renamed = work / "renamed"
    renamed.write_text((work / "dashed").read_text().replace("name=AaaSecond", "name=AaaFirst"))
    files.append((renamed, "/Applications/Probe.app/renamed"))
    oversized = work / "oversized"
    oversized.write_bytes((work / "again").read_bytes().ljust(8193, b" "))
    files.append((oversized, "/Applications/Probe.app/oversized"))
    return files


def exercise(guest, mouse):
    def page(label, click=None):
        if click:
            mouse(click, "left-down", "left-up", (950, 725))
        time.sleep(1)
        guest.screenshot(label)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{label}.png")) as image:
            return image.convert("RGB")

    def replace(leaf):
        guest.open_terminal()
        guest.enter(f"sudo mv /Applications/Probe.app/{leaf} /Applications/Probe.app/Info.conf")
        time.sleep(1)
        guest.key("ret")
        spawn = rb"spawn: '/System/bin/mv' -> T(\d+) "
        tid = re.search(spawn, guest.wait(spawn, 15))[1]
        guest.wait(rb"exit: tid=" + tid + rb" parent=\d+ code=0 ", 15)
        time.sleep(1)
        guest.key("alt-f4")
        time.sleep(3)

    launch(guest, True)
    listing = page("installed", (110, 222))
    first = page("first", (340, 210))
    replace("next")
    returned = page("returned")
    updated = page("updated", (110, 222))
    row = (305, 185, 470, 214)
    header = (243, 88, 920, 258)
    check(returned.crop(header) == updated.crop(header), "replaced shortcut still open")
    check(updated.crop(row) != listing.crop(row), "old launcher still listed")
    second = page("second", (340, 210))
    title = (360, 115, 565, 160)
    check(second.crop(title) != first.crop(title), "old title after replacement")
    print("PASS replaced launcher closed and new details opened", flush=True)

    page("back", (278, 94))
    replace("visible-first")
    check(page("focused").crop(header) == listing.crop(header), "visible shortcut stale after focus")
    replace("visible-second")
    check(page("refocused").crop(header) == updated.crop(header), "second focus left stale row")
    print("PASS focus refreshed the visible shortcut without a click", flush=True)

    # Replace the hidden row while another app's details have focus. Back
    # restores the previous list, so both click guards still see stale data.
    page("other-before-open", (715, 210))
    replace("original")
    stale = page("before-open", (278, 94))
    check(stale.crop(row) == updated.crop(row), "expected stale row before Open")
    start = guest.log.stat().st_size
    refreshed = page("after-open", (552, 210))
    check(refreshed.crop(header) == listing.crop(header), "Open did not restore original list")
    log = guest.log.read_bytes()[start:]
    check(b"/Applications/Probe.app" not in log, "unexpected launch request")
    restored = page("restored", (340, 210))
    check(restored.crop(title) == first.crop(title), "restored launcher title missing")
    print("PASS Open refreshed the stale row without launching its replacement", flush=True)

    page("back-again", (278, 94))
    page("other-before-title", (715, 210))
    replace("again")
    stale = page("before-title", (278, 94))
    check(stale.crop(row) == listing.crop(row), "expected stale row before title click")
    refreshed = page("after-title", (340, 210))
    check(refreshed.crop(header) == updated.crop(header), "title click opened stale details")
    selected = page("selected", (340, 210))
    check(selected.crop(title) == second.crop(title), "updated launcher title missing")
    print("PASS title click refreshed the stale row before opening details", flush=True)

    replace("spaced")
    spaced = page("spaced")
    spaced_detail = page("spaced-detail", (340, 210))
    check(spaced_detail.crop(title) == second.crop(title), "missing spaced shortcut")
    replace("dashed")
    dashed = page("dashed")
    check(dashed.crop(header) == spaced.crop(header), "changed link with same ID still open")
    check(page("dashed-detail", (340, 210)).crop(title) == second.crop(title), "missing dashed shortcut")
    print("PASS changed link closed details despite identical launcher ID and title", flush=True)

    replace("renamed")
    check(page("renamed").crop(title) == first.crop(title), "stale title after rename")
    renamed_list = page("renamed-list", (278, 94))
    check(renamed_list.crop(row) == listing.crop(row), "stale row after rename")
    check(page("renamed-detail", (340, 210)).crop(title) == first.crop(title), "rename lost")
    print("PASS renamed launcher kept its details and updated the list", flush=True)

    replace("oversized")
    returned = page("oversized")
    reselected = page("without-shortcut", (110, 222))
    check(returned.crop(header) == reselected.crop(header), "oversized shortcut still open")
    count = (245, 132, 325, 163)
    check(returned.crop(count) != updated.crop(count), "installed count unchanged")
    check(returned.crop(row) != renamed_list.crop(row), "unreadable launcher still listed")
    print("PASS oversized metadata closed the stale detail and removed its row")


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
