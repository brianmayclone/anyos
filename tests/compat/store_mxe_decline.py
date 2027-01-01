"""Decline macOS changes in an offline 1024x768 English guest.

Use --nvme --base build/common-base/clean --output build/mxe-decline.
The fixture is a synthetic bundle in the temporary overlay. Set TEST_MXE
to the candidate command and TEST_MXE_EXPIRY=1 for the 90-second timeout.
"""
import os
from pathlib import Path
import re
import time

from PIL import Image

from run import check
from store_keyboard import launch
from store_partial_setup import REMOVE, has_label, label_y
from store_versions import run_guest

SPAWN = rb"spawn: '/System/bin/mxe' -> T(\d+) "


def fixture(work):
    info = work / "Info.conf"
    info.write_text("id=org.test.aaa\nname=Aaa\nversion=1.0\nexec=Launch\n"
                    "mxe_id=org.test.aaa\nmxe_exec=Contents/MacOS/Aaa\n")
    files = [(info, "/Applications/Aaa.app/Info.conf")]
    if os.environ.get("TEST_MXE"):
        files.append((Path(os.environ["TEST_MXE"]).resolve(), "/System/bin/mxe"))
    return files


def exercise(guest, mouse):
    def capture(name):
        time.sleep(1.2)
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    def click(x, y):
        mouse((x, y), "left-down", "left-up", (950, 725))

    def decline(label):
        tid = re.search(SPAWN, guest.wait(SPAWN, 20))[1]
        time.sleep(2)
        guest.screenshot(label)
        guest.key("esc")
        guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=77 ", 20)

    guest.open_terminal()
    guest.command("mxe get --progress nonexistent-test-item", expected_status=1)
    guest.enter("mxe get --progress transmission")
    decline("download")
    print("PASS unknown package exits 1 and declined download exits 77", flush=True)
    store_tid = launch(guest, True)
    new_window = b"first_present tid=" + store_tid + b" win="
    click(110, 222)
    capture("installed")
    click(340, 210)
    detail = capture("detail")
    # Locate the Remove label even if the number of information rows changes.
    y = label_y(detail, 728, 66, 13, REMOVE)
    check(y is not None, "missing Remove")
    start = guest.log.stat().st_size
    click(760, y + 6)
    decline("remove")
    restored = capture("restored")
    check(has_label(restored, 728, 66, 13, REMOVE), "Remove missing after decline")
    check(restored.crop((351, 118, 617, 150)) == detail.crop((351, 118, 617, 150)),
          "selected bundle changed")
    log = guest.log.read_bytes()[start:]
    check(len(re.findall(SPAWN, log)) == 1, "unexpected retry")
    check(b"Removed /Applications/" not in log and new_window not in log,
          "unexpected removal or error dialog")
    print("PASS declined macOS removal keeps the page without an alert", flush=True)

    if os.environ.get("TEST_MXE_EXPIRY") != "1":
        return
    # Leave the second prompt unanswered. Use guest time to distinguish
    # expiry from an immediate refusal, even on a busy host.
    status = (245, 643, 830, 675)
    check(restored.crop(status) != detail.crop(status), "missing refusal status")
    start = guest.log.stat().st_size
    click(760, label_y(restored, 728, 66, 13, REMOVE) + 6)
    spawned = rb"\[(\d+)\] " + SPAWN
    begin, tid = re.search(spawned, guest.wait(spawned, 20)).groups()
    capture("pending")
    exited = rb"\[(\d+)\] lxe exit: tid=" + tid + rb" parent=\d+ code=77 "
    end = re.search(exited, guest.wait(exited, 140))[1]
    check(int(end) - int(begin) >= 90000, "approval ended before expiry")
    expired = capture("expired")
    check(expired.crop(status) == restored.crop(status), "different outcome after expiry")
    check(has_label(expired, 728, 66, 13, REMOVE), "Remove missing after expiry")
    log = guest.log.read_bytes()[start:]
    check(len(re.findall(SPAWN, log)) == 1 and new_window not in log,
          "unexpected retry or alert after expiry")
    print("PASS unanswered removal expired after", int(end) - int(begin), "guest ms")


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
