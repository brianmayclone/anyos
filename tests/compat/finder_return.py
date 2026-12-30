"""Finder refresh on Dock activation. Use the stock 1024x768 desktop with empty Downloads."""
import tempfile
import time
from pathlib import Path

from PIL import Image

from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, mouse):
    def click(x, y):
        mouse((x, y), "left-down", "left-up")
        time.sleep(1)

    def shot(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    def change(command):
        click(572, 724)  # Terminal
        guest.enter(command)
        time.sleep(1)
        click(392, 724)  # Existing Finder, no navigation or F5

    field_box = (178, 631, 232, 650)

    def rename(name):
        guest.key("f2")
        # Stop just before the blinking caret after kept.txt.
        field = shot(name).crop(field_box).tobytes()
        guest.key("esc")
        time.sleep(.5)
        return field

    guest.enter("touch Downloads/kept.txt")
    time.sleep(1)
    click(392, 724)
    click(144, 262)  # Downloads
    click(334, 224)
    mouse((392, 724))
    before = shot("before")
    original = rename("original")
    check(original != before.crop(field_box).tobytes(), "F2 did not open Rename")
    change("touch Downloads/added.txt")
    after = shot("returned")
    # The selected filename moves down by one row, including its highlight.
    label = before.crop((270, 211, 390, 236))
    check(label.getpixel((115, 10))[2] > 120, "missing initial list selection")
    check(label.tobytes() == after.crop((270, 243, 390, 268)).tobytes(),
          "selected file did not move to row two")
    check(rename("list") == original, "wrong list rename target")

    click(641, 157)  # Icons
    click(320, 224)
    mouse((424, 224))
    guest.send("sendkey shift 800")
    mouse("left-down", "left-up")
    time.sleep(1)
    selected = shot("selected")
    check(rename("target") == original, "Shift-click did not target kept.txt")
    change("touch Downloads/aaa.txt")
    moved = shot("moved")
    for x in (280, 384):
        check(selected.getpixel((x, 205))[2] > 120, "missing multi-selection")
        check(moved.getpixel((x + 104, 205)) == selected.getpixel((x, 205)),
              "icon selection did not follow insertion")
    check(rename("icons") == original, "rename followed the anchor instead of the active icon")
    change("rm Downloads/kept.txt")
    removed = shot("removed")
    check(rename("gone") == removed.crop(field_box).tobytes(), "removed rename target was reused")
    click(146, 293)  # Documents
    click(144, 262)
    reopened = shot("reopened")
    # Last icon disappeared. Compare with an independent fresh enumeration.
    region = (480, 190, 575, 278)
    check(removed.crop(region).tobytes() == reopened.crop(region).tobytes()
          != moved.crop(region).tobytes(), "removed icon still visible")
    # Activate the list by pressing its exposed right edge while Terminal
    # covers the middle. An insertion must not change the row under the mouse.
    click(676, 157)
    click(572, 724)
    guest.enter("touch Downloads/000.txt")
    time.sleep(1)
    mouse((880, 224), "left-down")
    time.sleep(.7)  # screenshot() adds .65 s before capture
    held = shot("held")
    mouse("left-up", (392, 724))
    time.sleep(2)
    released = shot("released")
    first = held.crop((270, 211, 390, 236))
    check(first.getpixel((115, 10))[2] > 120, "press did not select the old first row")
    check(first.tobytes() == released.crop((270, 243, 390, 268)).tobytes(),
          "selection moved during the press or did not follow insertion after release")
    print("PASS Finder Dock return, list and icon selection, rename target, removal and held click")


def open_icon(guest, mouse):
    """The first click activates Finder. Both clicks must reach the old icon."""
    def click(x, y):
        mouse((x, y), "left-down", "left-up")
        time.sleep(1)

    guest.enter("echo original > Downloads/kept.txt")
    time.sleep(1)
    click(392, 724)
    click(144, 262)
    click(641, 157)
    guest.screenshot("first")
    click(572, 724)
    # Leave the first row exposed, with Terminal still in front.
    mouse((500, 196), "left-down", (500, 250), (500, 355), "left-up")
    guest.enter("echo newcomer > Downloads/added.txt")
    time.sleep(1)
    guest.screenshot("covered")
    mouse((320, 224), "left-down", "left-up", "left-down", "left-up")
    time.sleep(2)
    guest.screenshot("activation")
    log = guest.log.read_bytes()
    check(b"/Applications/Notepad.app" in log, "no editor launch")
    if b"PERM_NEEDED for '/Applications/Notepad.app'" in log:
        guest.wait(rb"\[permdialog\] app_id='com.anyos.notepad'.*num_active=2", 10)
        # Stock first-run dialog on this disposable desktop. Leave only Files.
        click(651, 467)
        guest.screenshot("permissions")
        click(606, 527)
        time.sleep(2)
    guest.screenshot("opened")
    check(b"spawn: '/Applications/Notepad.app" in guest.log.read_bytes(), "editor did not start")
    guest.key("ctrl-end")
    guest.enter("marked")
    guest.key("ctrl-s")
    time.sleep(1)
    guest.screenshot("saved")
    guest.open_terminal()
    guest.command("grep marked Downloads/kept.txt")
    guest.command("grep newcomer Downloads/added.txt")
    guest.command("grep marked Downloads/added.txt", expected_status=1)
    guest.command("sync")
    print("PASS double-click edited only the original file")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--open-icon", action="store_true", help="double-click an inactive icon view")
    args = cli.parse_args()
    if not args.image:
        cli.error("provide --image")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, args.image, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
            (open_icon if args.open_icon else exercise)(guest, mouse)
