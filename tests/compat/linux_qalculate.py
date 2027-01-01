#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Qalculate 4.5 on the 1024x768 LXE desktop. Send input at window creation (#1952)."""
import re
import tempfile
import time
from pathlib import Path

from PIL import Image

from common_base import overlay
from linux_gui import boot, parser
from run import check, guest_diagnostics


def result(guest, name):
    """Compare the result digits, independently of selection and the input line."""
    time.sleep(1)
    guest.screenshot(name)
    with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as screen:
        check(screen.size == (1024, 768), "expected the default desktop")
        digits = screen.crop((850, 285, 903, 342)).convert("L")
        check(sum(digits.histogram()[:128]) > 50, f"{name}: no digits")
        return digits.tobytes()


def calculate(guest, name, delay):
    start = guest.log.stat().st_size
    guest.enter("lxe gui --user /usr/bin/qalculate-gtk")
    # Guest.wait polls every 200 ms. Look for creation more frequently so that
    # the first keystroke can reach a window still starting up.
    limit = time.monotonic() + 90
    with guest.log.open("rb") as log:
        log.seek(start)
        data = b""
        while time.monotonic() < limit:
            data += log.read()
            launcher = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", data)
            if launcher:
                window = rb" tid=" + launcher[1] + rb" win=\d+ size=802x516\b"
                if re.search(rb"create_window" + window, data):
                    break
            time.sleep(.005)
        else:
            raise TimeoutError(f"{name}: missing Qalculate window")
    if delay:
        time.sleep(delay)
    elapsed = time.monotonic()
    for key in ("7", "shift-bracket_right", "6", "ret"):
        guest.send("sendkey " + key + " 40")
    print(name, "first present seen at creation:", bool(re.search(rb"first_present" + window, data)),
          "send time (ms):", round(1000 * (time.monotonic() - elapsed)))
    time.sleep(2)
    answers = [result(guest, name + "-product")]
    for expression, suffix in (("75-32", "difference"), ("42", "literal42"), ("43", "literal43")):
        guest.key("ctrl-a")
        guest.enter(expression)
        answers.append(result(guest, name + "-" + suffix))
    guest.key("alt-f4")
    output = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), 30)
    check(re.search(guest.done, output), f"{name}: launcher failed")
    app = re.search(rb"execve: tid=(\d+) linux='/usr/bin/qalculate-gtk'", output)
    check(app and re.search(rb"lxe exit: tid=" + app[1] + rb" parent=\d+ code=0 ", output),
          f"{name}: Qalculate did not exit cleanly")
    check(answers[2] != answers[3] and answers[:2] == answers[2:], f"{name}: expected 42 then 43")
    print(name, "PASS 7*6=42, 75-32=43, exit 0")


def main():
    args = parser().parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as folder:
        disk = Path(folder) / "test.qcow2"
        overlay(args.build, disk, [])
        with boot(args, disk, install=True, fresh=True, online=True, cpus=4) as guest:
            guest.command("lxe apt install -y qalculate-gtk", 1200, expected_status=0)
            for name, delay in (("first", 0), ("settled", 4), ("again", 0)):
                calculate(guest, name, delay)
    errors = guest_diagnostics(guest.log.read_bytes())
    check(not errors, str(errors))


if __name__ == "__main__":
    main()
