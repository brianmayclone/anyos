#!/usr/bin/env python3
"""The mouse on the PS/2 port, at the start and after sleep, without any other
pointer. Its questions for touchpads must leave it a mouse with a wheel."""
from pathlib import Path
import base64
import re
import socket
import sys
import time

sys.path[:0] = [str(Path(__file__).parents[1] / name) for name in ("assist", "compat")]
from window import boot, check, parser
from xhci_hub import Qmp

# push rax; the call for sleep (726, 3); exit
SOURCE = base64.b64encode(bytes.fromhex("5048c7c0d602000048c7c3030000004d31d20f0548c7c0010000004831db0f05")).decode()


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    # vmport is the absolute pointer of VMware
    args.adjust_qemu = lambda cmd: [*cmd, "-machine", "q35,vmport=off", "-global", "ICH9-LPC.disable_s3=0"]
    qmp = str(out / "qmp")
    with boot(args, args.image, qmp=qmp) as guest:
        log = guest.log.read_bytes()
        found = re.search(rb"PS/2 port: mouse (\d) answers (.*)", log)
        check(b"PS/2 mouse initialized (IRQ12 registered=true)" in log, "no mouse")
        # Only with ANYOS_PS2_SYNAPTICS
        print(found[0].decode().strip() if found else "asked nothing", flush=True)
        check(not found or found[1] in (b"3", b"4"), "it is no mouse with a wheel any more")

        def move(name):
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(10)
                sock.connect(qmp)
                with sock.makefile("rb") as stream:
                    q = Qmp(sock, stream)
                    pictures = []
                    for step, (dx, dy) in enumerate([(-100, -100)] * 15 + [(20, 15)] * 10):
                        q.command("input-send-event", events=[{"type": "rel", "data": {"axis": a, "value": v}} for a, v in (("x", dx), ("y", dy))])
                        time.sleep(.04)
                        if step in (14, 24):
                            guest.screenshot(f"{name}-{step}")
                            pictures.append((out / f"verify-{name}-{step}.png").read_bytes())
            check(pictures[0] != pictures[1], f"the pointer does not move: {name}")

        guest.open_terminal()
        move("before")
        for _ in range(3):
            start = len(guest.log.read_bytes())
            for part in range(0, len(SOURCE), 36):
                guest.enter(f"echo {SOURCE[part:part + 36]} {'>>' if part else '>'} /tmp/s.b64")
            guest.enter("base64 -d /tmp/s.b64 > /tmp/s")
            guest.enter("chmod 755 /tmp/s")
            guest.enter("/tmp/s")
            guest.wait(rb"\[sleep\] going to sleep|lxe linux fault|sys_spawn: FAILED", 60)
            if b"[sleep] going to sleep" in guest.log.read_bytes()[start:]:
                break
            # On a busy host the guest repeats a key, see run.py.
            print("typed again", flush=True)
            time.sleep(3)
            guest.key("esc")  # the message about the crash
        else:
            check(False, "it does not go to sleep")
        time.sleep(6)
        guest.send("info status")
        guest.send("system_wakeup")
        time.sleep(8)
        guest.screenshot("awake")
        text = guest.log.read_bytes()
        print(*[l.decode(errors="replace") for l in text.splitlines() if b"[sleep]" in l][-8:], sep="\n", flush=True)
        check(b"is back" in text or b"awake after" in text, "it did not wake up")
        move("after")
    print("PASS")


if __name__ == "__main__":
    main()
