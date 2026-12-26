#!/usr/bin/env python3
"""Record the screen from a Linux program: refuse, allow, watch from outside, end."""
from pathlib import Path
import re
import subprocess
import tempfile
import time

from linux_gui import boot, parser, stage
from qmp_mouse import pointer
from run import check

# In the question at the right edge of the 1024x768 screen of a machine without sound
DENY, ALLOW, STOP = (799, 107), (930, 107), (864, 107)
SYMBOL = (946, 12)
STATE = rb"SCREEN [\d.]+ s: shared=(\d) core=(\d) copy=(\d) error=(\d)"
BLACK, PICTURE = (b"0",) * 4, (b"1", b"1", b"0", b"0")
NO_MEMORY = (b"0", b"0", b"0", b"1")


def prepare(root, opt):
    source = Path(__file__).with_name("linux_screen_record.c")
    subprocess.run(["cc", "-O2", "-Wall", "-Wextra", "-Werror", source, "-lxcb-shm", "-lxcb",
                    "-o", opt / "screen-record"], check=True)


def states(guest, start):
    return re.findall(STATE, guest.log.read_bytes()[start:])


def start(guest, seconds):
    at = len(guest.log.read_bytes())
    guest.enter(f"lxe gui --user /opt/screen-record {seconds} &")
    for _ in range(300):
        found = re.search(rb"SCREEN \d+x\d+ on (\S+)", guest.log.read_bytes()[at:])
        if found:
            return at, found[1].decode()
        time.sleep(.2)
    raise TimeoutError("the program does not start")


def exercise(guest, qmp):
    guest.command("lxe apt install -y base-files libc-bin coreutils libxcb-shm0 dbus", 600)
    with pointer(guest, qmp) as click:
        at, _ = start(guest, 14)
        time.sleep(4)
        guest.screenshot("question")
        check(states(guest, at) == [BLACK], "a picture without a consent")
        click(DENY, "down", "up")
        time.sleep(13)
        check(states(guest, at) == [BLACK], "a picture after the refusal")

        at, display = start(guest, 40)
        time.sleep(4)
        click(ALLOW, "down", "up")
        time.sleep(4)
        check(states(guest, at) == [BLACK, PICTURE], "no picture after the consent")
        # Another program, started on its own, finds the same display.
        inside = len(guest.log.read_bytes())
        guest.enter(f"lxe run --user /usr/bin/env DISPLAY={display} /opt/screen-record 6")
        time.sleep(9)
        guest.screenshot("recording")
        seen = states(guest, inside)
        check(seen in ([BLACK], [NO_MEMORY]), f"another program saw {seen}")

        inside = len(guest.log.read_bytes())
        click(SYMBOL, "down", "up")
        time.sleep(1.5)
        guest.screenshot("menu")
        click(STOP, "down", "up")
        time.sleep(5)
        check(states(guest, inside) == [BLACK], "a picture after the end")
        rates = [float(r) for r in re.findall(rb"SCREEN ([\d.]+) pictures/s", guest.log.read_bytes())]
        print("pictures/s", *rates, flush=True)
    print("screen recording: PASS", flush=True)


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = stage(args, prepare)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, disk, install=True, qmp=qmp) as guest:
            exercise(guest, qmp)


if __name__ == "__main__":
    main()
