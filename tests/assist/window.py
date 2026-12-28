#!/usr/bin/env python3
"""The app in a virtual machine, with the desk and the test relay on this
computer: plug it in, type a number, watch, read the devices, end it.

The visit goes on in a session of its own, also after a restart, and ends at
the sign-in. With --crash the computer is reset again and again instead.

German, 1024x768, ordinary user. --image is build/anyos-uefi.img, built with
-DANYOS_DRIVER_ASSISTANCE=ON and ASSIST_RELAY=http://10.0.2.2:8894 in the
environment. It is not changed. Build tools/assistdesk before. With --firebase
and the file with the secret of the desk everything goes over the real relay,
and the image has to be built with ASSIST_RELAY=firebase. The pictures are for
looking at them.
"""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import urllib.request

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Remote/app")
SOURCE = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(SOURCE / "tests/compat"))
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check

NAME = "Remote Driver Assistance"
APP = f"/Applications/{NAME}.app"
PRIMARY = (690, 602)  # the window is 480x456 and centred
SECOND = (564, 602)
APPROVE = (620, 505)  # the question for an administrator
RESTARTS = 5
DESK = SOURCE / "tools/assistdesk/target/x86_64-unknown-linux-gnu/release/assistdesk"


def post(address, path, body, **headers):
    request = urllib.request.Request(address + path, json.dumps(body).encode(), {k.replace("_", "-"): v for k, v in headers.items()})
    with urllib.request.urlopen(request, timeout=150) as answer:
        return json.load(answer)


def program(*command):
    process = subprocess.Popen(list(map(str, command)), stdout=subprocess.PIPE, text=True)
    return process, process.stdout.readline().strip()


def starts(guest):
    """The computer starts again, with its messages on the serial port."""
    guest.wait(rb"\[UEFI\] Framebuffer:", 90)
    # The menu waits only a moment, and the keyboard may not be ready at once.
    for _ in range(4):
        time.sleep(.5)
        guest.key("v")


def exercise(guest, socket, desk, folder, crash):
    def visit():
        with urllib.request.urlopen(desk + "/api/state", timeout=10) as answer:
            return json.load(answer)["visits"][0]

    def until(what, done):
        end = time.monotonic() + 40
        while not done():
            check(time.monotonic() < end, what)
            time.sleep(.2)

    def plug(on):
        guest.send(f"o /b 0x2ef {int(on)}")

    ticket = post(desk, "/api/ticket", {"note": "VM", "hours": 1}, X_Assist_Page="1")
    guest.open_terminal()
    guest.enter(f'"{APP}/{NAME}" &')
    time.sleep(5)
    guest.screenshot("consent")
    with pointer(guest, socket) as mouse:
        def click(place):
            mouse(place, "left-down", "left-up", (804, 700))
            time.sleep(.6)

        click(PRIMARY)
        guest.wait(rb"ASSIST Power", 20)
        time.sleep(1)
        guest.screenshot("power")
        plug(True)
        guest.wait(rb"ASSIST Number", 30)
        guest.text("123")
        click(PRIMARY)
        guest.screenshot("short")
        guest.text("456789012")
        guest.screenshot("typed")
        click(PRIMARY)
        guest.wait(rb"ASSIST Asking", 20)
        time.sleep(2)
        guest.screenshot("permission")
        click(APPROVE)
        guest.wait(rb"ASSIST Over\(WrongNumber\)", 40)
        guest.screenshot("wrong")
        click(SECOND)
        guest.wait(rb"ASSIST Number", 20)
        guest.text(ticket["ticket"].replace(" ", ""))
        guest.screenshot("number")
        click(PRIMARY)
        guest.wait(rb"ASSIST SigningOut", 40)
        guest.wait(rb"a visit for drivers instead of the sign-in", 40)
        guest.wait(rb"ASSIST Visit\(Looking", 40)
        time.sleep(1)
        guest.screenshot("visit")
        until("the desk does not see the computer", lambda: visit()["connected"])

        config = folder / "sessions" / ticket["id"] / "mcp.json"
        until("no session", config.is_file)
        key = json.loads(config.read_text())["mcpServers"]["visit"]["env"]["ASSIST_KEY"]

        def tool(tool, /, **arguments):
            answer = post(desk, "/api/tool", {"tool": tool, "arguments": arguments}, X_Assist_Key=key)
            return answer.get("text") or answer["error"]

        devices = tool("devices")
        print(devices)
        check("1af4:" in devices and "8086:" in devices, "no devices")
        log = tool("log")
        (guest.log.with_name("sent.txt")).write_text(log)
        check("TCP: connected" in log and "exfat-commit" not in log, "no messages of the kernel, or useless ones")
        check("52:54:00" not in log.lower(), "a network address was sent")
        check(tool("log") != log, "messages came twice")
        first = next(l.split()[0] for l in devices.splitlines() if "1af4:" in l)
        print(tool("config", device=first), tool("table", name="DSDT"), tool("status"), sep="\n")
        check(tool("say", phase="reading", device=first) == "done", "nothing was shown")
        if not visit()["tries"]:
            # A stable version. The person never reads that a driver is tried.
            post(desk, "/api/drivers", {"id": ticket["id"], "allowed": True}, X_Assist_Page="1")
            for phase in ("building", "trying"):
                check("tries no drivers" in tool("say", phase=phase), f"it says {phase}")
            check("tries no drivers" in tool("test_graphics", driver="i915"), "a test of graphics")
            print("This version only reads")
        guest.wait(rb"ASSIST Visit\(Reading", 20)
        guest.screenshot("reading")
        plug(False)
        guest.wait(rb"ASSIST power Battery", 30)
        time.sleep(1)
        guest.screenshot("unplugged")
        guest.send("set_link n0 off")
        guest.wait(rb"ASSIST Interrupted", 150)
        guest.screenshot("interrupted")
        guest.send("set_link n0 on")
        guest.wait(rb"ASSIST Visit\(Looking", 150)
        until("not connected again", lambda: visit()["connected"])
        check("1af4:" in tool("devices"), "no devices after the interruption")
        check(tool("restart") == "done", "no restart")
        guest.wait(rb"ASSIST Visit\(Restarting", 20)
        guest.screenshot("restarting")
        starts(guest)
        guest.wait(rb"driver visit: goes on, 4 more restarts", 60)
        guest.wait(rb"a visit for drivers instead of the sign-in", 90)
        guest.wait(rb"ASSIST Visit\(Looking", 90)
        until("not connected after the restart", lambda: visit()["connected"])
        log, devices = tool("log"), tool("devices")
        check("driver visit: goes on" in log or "networkd" in log or "TCP" in log, f"no messages after the restart: {log[:200]}")
        check("1af4:" in devices, f"no devices after the restart: {devices[:200]}")
        time.sleep(1)
        guest.screenshot("again")
        if crash:
            # The one before does not count, it was connected again.
            guest.send("set_link n0 off")
            for left in range(RESTARTS - 1, -1, -1):
                guest.send("system_reset")
                starts(guest)
                guest.wait(rb"driver visit: goes on, %d more restarts" % left, 60)
                guest.wait(rb"a visit for drivers instead of the sign-in", 90)
            guest.send("system_reset")
            starts(guest)
            guest.wait(rb"driver visit: does not go on after this start", 60)
            guest.send("set_link n0 on")
        else:
            begun = time.monotonic()
            click(PRIMARY)
            guest.wait(rb"ASSIST Over\(Here\)", 20)
            guest.screenshot("ended")
            until("the desk does not know the end", lambda: visit()["over"] == "ended there")
            print(f"The desk knew it after {time.monotonic() - begun:.1f} s")
            mouse(PRIMARY, "left-down", "left-up")  # the mouse is gone right after
            starts(guest)
        start = len(guest.log.read_bytes())
        guest.wait_login_ready()
        time.sleep(1)
        guest.screenshot("sign-in")
        check(b"instead of the sign-in" not in guest.log.read_bytes()[start:], "the visit goes on")
    refused = [line for line in guest.log.read_bytes().splitlines() if b"during a visit for drivers" in line
               and b"kill" not in line]  # must not work
    check(not refused, f"the program needs more calls: {refused[:5]}")
    print("PASS see the pictures")


@contextmanager
def developer(folder, firebase=None, more=(), started=None):
    """The desk and a relay for it. Returns the address of the desk. The last
    process in `started` is the desk, others that are added end with it."""
    folder.mkdir()
    secret, address = firebase or folder / "secret", "firebase"
    if not firebase:
        secret.write_text("desk")
        address = "http://127.0.0.1:8894"
    claude = folder / "claude"  # only so that there is a key for its tools
    claude.write_text("#!/bin/sh\nexec sleep 600\n")
    claude.chmod(0o700)
    started = [] if started is None else started
    try:
        if not firebase:
            relay, _ = program("python3", SOURCE / "tests/assist/relay.py", "--port", 8894, "--secret", "desk")
            started.append(relay)
        desk, address = program(DESK, "--port", 0, "--relay", address, "--secret", secret,
                                "--folder", folder, "--claude", claude, *more)
        started.append(desk)
        yield address
    finally:
        for process in reversed(started):
            process.kill()
            process.wait()
        for session in (folder / "sessions").glob("*"):
            subprocess.run(["tmux", "kill-session", "-t", f"=assist-{session.name}"], capture_output=True)


def main():
    cli = parser()
    cli.add_argument("--crash", action="store_true")
    cli.add_argument("--firebase", type=Path, metavar="SECRET")
    args = cli.parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    subprocess.run(["iasl", "-p", out / "battery", SOURCE / "tests/assist/battery.asl"], check=True, capture_output=True)
    args.adjust_qemu = lambda cmd: [*(c for c in cmd if c != "-no-reboot"), "-acpitable", f"file={out / 'battery.aml'}",
                                    "-chardev", "null,id=plug", "-device", "isa-serial,chardev=plug,iobase=0x2e8,irq=5,index=3"]
    socket = str(out / "qmp")
    with developer(out / "desk", args.firebase) as address, \
            boot(args, args.image, qmp=socket, online=True, standard_user=True, fresh=True) as guest:
        try:
            exercise(guest, socket, address, out / "desk", args.crash)
        except Exception:
            guest.screenshot("failed")
            raise


if __name__ == "__main__":
    main()
