#!/usr/bin/env python3
"""Every page of the app in German, as pictures for looking at them. Same
--image as window.py, with the test relay. As root, who may set the language.
"""
from pathlib import Path
import json
import time

from window import APP, APPROVE, NAME, PRIMARY, SECOND, boot, check, developer, parser, pointer, post

PHASES = "reading", "writing", "building", "trying", "works", "works-not", "waiting", "finished"


def exercise(guest, qmp, desk, folder):
    guest.open_terminal()
    guest.enter("echo de > /System/settings/language.conf")
    time.sleep(2)
    guest.enter("reboot")  # the desktop reads it when it starts
    guest.login(True)
    ticket = post(desk, "/api/ticket", {"note": "VM", "hours": 1}, X_Assist_Page="1")
    guest.enter(f'"{APP}/{NAME}" &')
    time.sleep(5)
    guest.screenshot("consent")
    with pointer(guest, qmp) as mouse:
        def click(place):
            mouse(place, "left-down", "left-up", (804, 700))
            time.sleep(.6)

        click(PRIMARY)
        guest.wait(rb"ASSIST Power", 20)
        time.sleep(1)
        guest.screenshot("power")
        click(PRIMARY)
        guest.wait(rb"ASSIST Number", 20)
        guest.text("123456789012")
        guest.screenshot("number")
        click(PRIMARY)
        guest.wait(rb"ASSIST Asking", 20)
        time.sleep(2)
        guest.screenshot("permission")
        click(APPROVE)
        guest.wait(rb"ASSIST Over\(WrongNumber\)", 60)
        time.sleep(1)
        guest.screenshot("wrong")
        click(SECOND)
        guest.wait(rb"ASSIST Number", 20)
        guest.text(ticket["ticket"].replace(" ", ""))
        click(PRIMARY)
        guest.wait(rb"ASSIST SigningOut", 60)
        time.sleep(1)
        guest.screenshot("signing-out")
        guest.wait(rb"ASSIST Visit\(Looking", 90)
        config = folder / "sessions" / ticket["id"] / "mcp.json"
        while not config.is_file():
            time.sleep(.2)
        key = json.loads(config.read_text())["mcpServers"]["visit"]["env"]["ASSIST_KEY"]

        def tool(name, **arguments):
            answer = post(desk, "/api/tool", {"tool": name, "arguments": arguments}, X_Assist_Key=key)
            return answer.get("text") or answer["error"]

        devices = tool("devices")
        tool("log")
        device = next(line.split()[0] for line in devices.splitlines() if "1af4:" in line)
        for line in tool("work").splitlines():
            if "| OPEN" in line:
                print(tool("decide", device=line.split()[0], state="given-up", text="only a test"))
        if tool("wifi", ask=True) == "done":  # only with ASSIST_TEST_RADIO
            guest.wait(rb"ASSIST Wireless", 20)
            time.sleep(3)
            guest.screenshot("networks")
            click(SECOND)
        # An interruption has the button for the wireless networks.
        guest.send("set_link n0 off")
        guest.wait(rb"ASSIST Interrupted", 150)
        time.sleep(1)
        guest.screenshot("interrupted")
        guest.send("set_link n0 on")
        while "1af4:" not in tool("devices"):
            time.sleep(1)
        for phase in PHASES:
            said = tool("say", phase=phase, device=device)
            check(said == "done", f"{phase}: {said}")
            time.sleep(1)
            guest.screenshot(phase)
        click(PRIMARY)
        guest.wait(rb"ASSIST Over\(Here\)", 20)
        time.sleep(1)
        guest.screenshot("ended")


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    args.adjust_qemu = lambda cmd: [c for c in cmd if c != "-no-reboot"]
    with developer(out / "desk") as desk:
        qmp = str(out / "qmp")
        with boot(args, args.image, qmp=qmp, online=True, fresh=True) as guest:
            try:
                exercise(guest, qmp, desk, out / "desk")
            except Exception:
                guest.screenshot("failed")
                raise
    print("PASS see the pictures")


if __name__ == "__main__":
    main()
