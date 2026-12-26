#!/usr/bin/env python3
"""Root is signed in, and its Linux programs run as user 1000. anyOS asks for
these programs before they can record. Another process with that number gets no
question, and neither does a program that is left from an earlier sign-in. The
microphone is a file with a tone, no device of the host is used."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE/Mikrofon als Administrator")
from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from run import check
from synthetic_microphone import answer, microphone

HERE = Path(__file__).resolve().parent
PROGRAM = "/opt/microphone"
HOME = "/home/lxe-0"
LOG_OUT = (80, 191)  # In the menu of the logo.

cli = parser()
cli.add_argument("--unfixed", action="store_true", help="show that a kernel without the fix never asks")
args = cli.parse_args()
args.output = args.output.resolve()
args.output.mkdir(parents=True)
base = (ROOT / "current").resolve(strict=True)
program, disk = args.output / "microphone", args.output / "test.qcow2"
subprocess.run(["cc", "-static", "-O2", "-Wall", "-Werror", HERE / "linux_microphone.c", "-o", program], check=True)
changed = [(program, f"/System/var/lxe/rootfs{PROGRAM}")]
if args.kernel:
    changed.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
overlay(base, disk, changed)
if args.kernel:
    inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve(strict=True))
args.adjust_qemu = lambda command: command + microphone(args.output / "sound")



def sign_out(guest, mouse):
    mouse((18, 12), "left-down", "left-up")
    time.sleep(1)
    guest.screenshot("menu")
    mouse(LOG_OUT, "left-down", "left-up")
    guest.wait(rb"compositor: logged out", 30)


q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, online=False) as guest:
    guest.open_terminal()
    with pointer(guest, q) as mouse:
        def run(command, text, question=None, allow=True):
            print(command, flush=True)
            guest.enter(command)
            if question:
                answer(guest, mouse, args.output, question, allow)
            out = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 60)
            check(text in out, f"{command}: {out[-600:]!r}")

        nobody = b"nobody can be asked"
        heard = b"heard the tone"
        user = f"lxe run --user {PROGRAM}"
        if args.unfixed:
            run(user, nobody)
        else:
            run(user, heard, "command")
            run(user + " child", heard, "child")
            run(f"lxe gui --user {PROGRAM}", heard, "window")
            run(user, b"microphone: refused", "refused", allow=False)
        run(f"lxe run {PROGRAM} 1000", nobody)
        run(f"lxe run {PROGRAM} 1001", nobody)
        if not args.unfixed:
            # The owner of a file never becomes the user of a program. anyOS
            # does not even keep the set-user-ID bit.
            for command in (f"cp {PROGRAM} {PROGRAM}-owned", f"chown 1001 {PROGRAM}-owned", f"chmod 4755 {PROGRAM}-owned"):
                run("lxe run /bin/" + command, b"")
            run("lxe run /bin/ls -n /opt", b"-rwxr-xr-x 1 1001")
            run(user + "-owned", b"uid 1000 asks", "owned")

            run(f"{user} later {HOME}/go {HOME}/answer", b"")
            run(f"lxe run --user /bin/cat {HOME}/answer", b"microphone: waits")
            sign_out(guest, mouse)
            guest.wait_login_ready()
            time.sleep(1.5)
            guest.key("ret")
            guest.wait(rb"authenticated as root|authentication complete, uid=0|dock: screen_size=", 60)
            time.sleep(6)
            guest.open_terminal()
            run(f"lxe run --user /bin/touch {HOME}/go", b"")
            time.sleep(3)
            guest.screenshot("again")
            guest.enter(f"lxe run --user /bin/cat {HOME}/answer")
            left = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 60)
            check(b"microphone: waits" in left, f"{left[-600:]!r}")
            check(b"asks" not in left or nobody in left, f"{left[-600:]!r}")
            print("the program of the earlier sign-in", "gets no question" if nobody in left else "has ended", flush=True)
            run(user, heard, "new")
print("PASS " + ("nobody is asked for Linux programs of root" if args.unfixed else
      "the user is asked for Linux programs of root, not for others with their number"), flush=True)
