#!/usr/bin/env python3
"""Exercise Debian Writer and Calc on the anyOS desktop in a disposable image."""
import re
import time
from PIL import Image, ImageChops

from linux_gui import boot, parser, stage
from run import check


def screen(guest, name):
    guest.screenshot(name)
    with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
        return image.convert("L")


def close(guest):
    guest.key("ctrl-q")
    output = guest.wait(guest.done, 45)
    check(b"[ERROR]" not in output, "LibreOffice exited with an error")
    time.sleep(1)


def save(guest, path):
    guest.key("ctrl-s")
    time.sleep(8)
    guest.key("ctrl-a")
    guest.enter(path)
    guest.wait(rb"\[exfat-commit\] path=\S+" + re.escape(path.encode()) + rb" size=[1-9]\d{3,} ", 45)
    time.sleep(3)


def writer(guest):
    print("Writer: create, save and close", flush=True)
    path = "/home/lxe-0/roundtrip.odt"
    guest.enter("lxe libreoffice")
    time.sleep(22)
    guest.enter("anyos writer document")
    time.sleep(2)
    box = (152, 242, 500, 300)
    before = screen(guest, "writer").crop(box)
    check(sum(before.histogram()[:128]) > 200, "missing Writer text")
    save(guest, path)
    close(guest)
    return path, before


def verify(guest, path, before):
    print("Writer: reopen offline", flush=True)
    version = guest.command("lxe libreoffice --version")
    check(b"LibreOffice 7.4" in version, "unexpected version")
    guest.enter("lxe libreoffice " + path)
    time.sleep(18)
    after = screen(guest, "reopen").crop((152, 242, 500, 300))
    # Exclude the blinking caret on the empty second line.
    check(sum(ImageChops.difference(before, after).histogram()[100:]) < 45,
          "Writer text changed on disk")
    close(guest)

    print("Calc: compare =A1+A2 to the literal 42", flush=True)
    guest.enter("lxe libreoffice --calc")
    time.sleep(18)
    enter_formula(guest)
    save(guest, "/home/lxe-0/formula.ods")
    close(guest)
    print("PASS Writer ODT round trip, Calc formula and ODS save", flush=True)


def enter_formula(guest):
    def wait_row(row):
        # Wait for the selection to advance. Formula completion and repaint
        # can outlast the keyboard queue on a busy guest.
        deadline = time.monotonic() + 40
        while time.monotonic() < deadline:
            image = screen(guest, "calc")
            if image.getpixel((8, 182 + (row - 1) * 17)) < 30:
                return image
        raise TimeoutError(f"Calc did not select row {row}")

    guest.enter("12")
    wait_row(2)
    guest.enter("30")
    wait_row(3)
    # German layout, shift-0 is '=' and bracket_right is '+'.
    for key in ["shift-0", "a", "1", "bracket_right", "a", "2", "ret"]:
        guest.key(key)
    wait_row(4)
    guest.enter("42")
    image = wait_row(5)

    def cell(y):
        return image.crop((42, y, 117, y + 13))
    check(sum(cell(214).histogram()[:128]) > 10 and cell(214) == cell(231)
          and cell(214) != cell(197), "Calc did not evaluate 12 + 30 to 42")


def store_calc(guest, click):
    """First-run desktop, formula, save, full restart, reload and recalculate."""
    path = "/home/lxe-1000/formula.ods"

    def launch(first):
        click(552, 189)
        if first:
            guest.wait(rb"PERM_NEEDED for '/Applications/LibreOffice Calc.app'")
            time.sleep(1)
            guest.key("ret")
        guest.wait(rb"execve: .*linux='/usr/lib/libreoffice/program/oosplash'")
        output = guest.wait(rb"first_present tid=.*size=1024x768|no valid pipe path found", 90)
        check(b"no valid pipe path" not in output, "unwritable desktop IPC directory")
        if first:
            guest.wait(rb"first_present tid=.*size=535x215", 45)
            guest.screenshot("tip")
            guest.key("ret")
            time.sleep(1)
            click(965, 178)  # Dismiss the release notes bar.
        time.sleep(3)

    launch(True)
    enter_formula(guest)
    save(guest, path)
    guest.screenshot("saved")
    guest.key("ctrl-q")
    time.sleep(4)
    launch(False)
    guest.key("ctrl-o")
    time.sleep(5)
    guest.key("ctrl-a")
    guest.enter(path)
    # Reading an ODS can block for several seconds during first use.
    # Do not send cell navigation to the previous, still blank sheet.
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        loaded = screen(guest, "loading")
        result = loaded.crop((42, 214, 116, 227))
        if result == loaded.crop((42, 231, 116, 244)) and sum(result.histogram()[:128]) > 10:
            break
    else:
        raise TimeoutError("saved formula did not reopen with the expected result")
    for key in ("ctrl-home", "down", "down"):
        guest.key(key)
    time.sleep(1)
    sheet = screen(guest, "reopened")
    guest.key("ctrl-home")
    time.sleep(.6)
    guest.enter("15")
    time.sleep(2)
    edited = screen(guest, "edited")
    check(edited.crop((42, 214, 116, 227)) != sheet.crop((42, 214, 116, 227))
          and edited.crop((42, 231, 116, 244)) == sheet.crop((42, 231, 116, 244)),
          "editing A1 did not recalculate A3 independently of the literal A4")
    guest.key("ctrl-s")
    time.sleep(3)
    guest.key("ctrl-q")
    print("PASS Store Calc under UID 1000, formula, save, restart and recalculation", flush=True)


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args)
    if args.image:
        # Keep all writes in a snapshot of the caller's installed disk.
        with boot(args, disk) as guest:
            verify(guest, *writer(guest))
    else:
        with boot(args, disk, install=True) as guest:
            out = guest.command("lxe libreoffice --setup", timeout=1500)
            check(b"libreoffice: ready" in out, "incomplete installation")
            saved = writer(guest)
            guest.enter("sync")
            time.sleep(3)
        with boot(args, disk) as guest:
            verify(guest, *saved)


if __name__ == "__main__":
    main()
