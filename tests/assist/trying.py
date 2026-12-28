#!/usr/bin/env python3
"""Drivers that are tried during a visit, with QEMU's teaching device: two at
the same time, unloading, one with a wrong device, and one that crashes the
computer, which starts again by itself without it.

--case starting ends the visit while a driver still starts, --case stays with a
driver that does not go. Nobody can sign in before the first is unloaded, and
with the second not before a restart. --case here ends it with the button in the
window, --case time with a ticket that runs out. --case done shows the wireless
networks and the results, with an image built with ASSIST_TEST_RADIO=1 in the
environment. --case faults has drivers that
report an error, hang, and crash after their start or while they go. --case power cuts the power while a driver
runs, and tests a driver for graphics in one start.

--image as for window.py with the test relay, for --case power also with a file
i915.mod. --key is the private key whose
public half is in that kernel. Build tools/assistdesk and tools/assistsign before.
"""
from pathlib import Path
import json
import socket
import tempfile
import time
import urllib.request

from window import APP, APPROVE, NAME, PRIMARY, SECOND, SOURCE, boot, check, developer, parser, pointer, post, program, starts
from xhci_hub import Qmp

SIGNER = SOURCE / "tools/assistsign/target/x86_64-unknown-linux-gnu/release/assistsign"
DRIVER = """#include "anyos_module.h"
static struct ak_pci card;
static volatile uint32_t *regs;
int anyos_module_init(void)
{
	unsigned found = 0;
	struct ak_pci other;
	for (unsigned i = 0; ak_pci_at(i, &other); i++)
		found += other.vendor != 0x1234;
	if (found || !ak_pci_at(0, &card))
		return -19;
	if (ak_map_range(0xfee00000, 4096, AK_UNCACHED)) /* not of this device */
		return -1;
	ak_pci_bars(&card);
	regs = ak_map_range(card.bar[0].address, 4096, AK_UNCACHED);
	if (!regs)
		return -12;
	regs[1] = 0x12345678;
	ak_log(regs[1] == ~0x12345678u ? "the device answers" : "the device is silent");
	CRASH
	return 0;
}
int anyos_module_exit(void)
{
	/* Others were loaded meanwhile. It still finds its own device only. */
	struct ak_pci again;
	if (ak_pci_at(1, &again) || !ak_pci_at(0, &again) || again.slot != card.slot)
		return -1;
	ak_unmap((void *)regs, 4096);
	return 0;
}
"""


# Switched on by the driver, and off again before it goes.
DMA = """uint32_t command;
	ak_pci_read(&card, 4, 2, &command);
	if (command & 4)
		return -5;
	ak_pci_write(&card, 4, 2, command | 4);"""


# On the page for the wireless network, see `PRIMARY`
NETWORKS = (440, 407)
SECRET = (500, 453)
CRASH = "*(volatile int *)0xdead000000000000 = 1;"


def until(what, done, seconds=40):
    end = time.monotonic() + seconds
    while not (result := done()):
        check(time.monotonic() < end, what)
        time.sleep(.3)
    return result


def connect(guest, qmp, desk, folder, case):
    """Begins a visit. Returns its ticket, the tools of the session and the teaching devices."""
    ticket = post(desk, "/api/ticket", {"note": "VM", "hours": 1}, X_Assist_Page="1")
    guest.open_terminal()
    guest.enter(f'"{APP}/{NAME}" &')
    time.sleep(5)
    with pointer(guest, qmp) as mouse:
        def click(place):
            mouse(place, "left-down", "left-up", (804, 700))
            time.sleep(.6)

        click(PRIMARY)
        guest.wait(rb"ASSIST Power", 20)
        time.sleep(1)
        click(PRIMARY)
        guest.wait(rb"ASSIST Number", 20)
        guest.text(ticket["ticket"].replace(" ", ""))
        click(PRIMARY)
        guest.wait(rb"ASSIST Asking", 20)
        time.sleep(2)
        click(APPROVE)
        guest.wait(rb"ASSIST Visit\(Looking", 90)
    config = folder / "sessions" / ticket["id"] / "mcp.json"
    until("no session", config.is_file)
    key = json.loads(config.read_text())["mcpServers"]["visit"]["env"]["ASSIST_KEY"]

    def tool(name, /, **arguments):
        answer = post(desk, "/api/tool", {"tool": name, "arguments": arguments}, X_Assist_Key=key)
        text = answer.get("text") or answer.get("error") or ""
        print(name, arguments.get("driver", ""), "->", text[:300], flush=True)
        return text

    devices = tool("devices")
    edu = [line.split()[0] for line in devices.splitlines() if "1234:11e8" in line]
    check(len(edu) == 2, "no teaching devices")
    post(desk, "/api/drivers", {"id": ticket["id"], "allowed": case != "main"}, X_Assist_Page="1")
    return ticket, tool, edu


def cut(qmp):
    """The computer loses its power and is switched on again."""
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(10)
        sock.connect(qmp)
        with sock.makefile("rb") as stream:
            Qmp(sock, stream).command("system_reset")


def power(guest, qmp, desk, folder):
    ticket, tool, edu = connect(guest, qmp, desk, folder, "power")
    # What the session may ask for beyond the list
    check(tool("config", device=edu[0]).startswith("0000: 34 12 e8 11"), "no configuration space")
    check("no such device" in tool("config", device="00:1e.7"), "a device that is not there")
    check(tool("table", name="FACP").splitlines()[1].startswith("0000: 46 41 43 50"), "no table")
    check("found at: 0x" in tool("table", name="DSDT", search="PCI0"), "nothing in the table")

    def visit():
        with urllib.request.urlopen(desk + "/api/state", timeout=10) as answer:
            return json.load(answer)["visits"][0]

    check(tool("write_source", driver="running", file="driver.c", text=DRIVER.replace("CRASH", "")) == "written", "not written")
    check(tool("try_driver", driver="running", device=edu[0]).startswith("done"), "the driver was refused")
    until("not running", lambda: "running\trunning" in tool("status"))
    start = len(guest.log.read_bytes())
    cut(qmp)
    until("does not go on", lambda: b"driver visit: goes on, 4 more restarts" in guest.log.read_bytes()[start:], 90)
    until("not connected again", lambda: visit()["connected"] and visit()["crashed"] == "running", 90)
    check("no driver loaded" in tool("status"), "a driver came back by itself")
    check(b"Module running" not in guest.log.read_bytes()[start:], "the driver was loaded again")

    # One start with a driver for graphics, although this computer has no such card
    check("does not contain" in tool("test_graphics", driver="amdgpu"), "a driver that is not offered")
    start = len(guest.log.read_bytes())
    check(tool("test_graphics", driver="i915") == "done", "no test of graphics")
    until("no start with it", lambda: b"driver visit: this start tests i915" in guest.log.read_bytes()[start:], 90)
    until("not connected after the test", lambda: visit()["connected"], 90)
    check("this start tests i915" in tool("log"), "the session does not see it")
    start = len(guest.log.read_bytes())
    cut(qmp)
    until("does not go on", lambda: b"driver visit: goes on" in guest.log.read_bytes()[start:], 90)
    # The desk notices only after a while that the old connection is gone.
    until("not connected", lambda: "no driver loaded" in tool("status"), 90)
    check(b"this start tests" not in guest.log.read_bytes()[start:], "tested twice")

    # The end while the power goes: an ordinary start with a sign-in
    check(tool("try_driver", driver="running", device=edu[0]).startswith("done"), "the driver was refused")
    until("not running", lambda: "running\trunning" in tool("status"))
    post(desk, "/api/end", {"id": ticket["id"]}, X_Assist_Page="1")
    guest.wait(rb"driver visit: over", 40)
    start = len(guest.log.read_bytes())
    cut(qmp)
    starts(guest)
    guest.wait_login_ready()
    check(b"goes on" not in guest.log.read_bytes()[start:], "the visit goes on")


def state_of(desk):
    with urllib.request.urlopen(desk + "/api/state", timeout=10) as answer:
        return json.load(answer)["visits"][0]


def faults(guest, qmp, desk, folder):
    """None of these drivers may end the visit or keep the next one away."""
    ticket, tool, edu = connect(guest, qmp, desk, folder, "faults")

    def write(name, text):
        check(tool("write_source", driver=name, file="driver.c", text=text) == "written", "not written")

    def wait(name, wanted):
        until(f"{name} is not {wanted}", lambda: f"{name}\t{wanted}" in tool("status"))

    def again(name, start):
        until("does not go on", lambda: b"driver visit: goes on, 4 more restarts" in guest.log.read_bytes()[start:], 120)
        until("not connected again", lambda: (v := state_of(desk))["connected"] and v["crashed"] == name
              and "no driver loaded" in tool("status"), 120)

    good = DRIVER.replace("CRASH", "")
    # An error is told, and the corrected driver has the same name.
    write("error", DRIVER.replace("CRASH", "ak_unmap((void *)regs, 4096); return -5;"))
    check(tool("try_driver", driver="error", device=edu[0]).startswith("done"), "the driver was refused")
    until("no error", lambda: "error\tfailed" in tool("status") or "error\tunloaded" in tool("status"))
    check("-5" in tool("status"), "the error is not told")
    tool("unload", driver="error")
    write("error", good)
    check(tool("try_driver", driver="error", device=edu[0]).startswith("done"), "the corrected driver was refused")
    wait("error", "running")

    # After its start, in a thread of its own
    late = good.replace("int anyos_module_init", f"static void late(void *arg)\n{{\n\t(void)arg;\n\tak_sleep_us(4000000);\n\t{CRASH}\n}}\nint anyos_module_init", 1)
    write("late", late.replace("\treturn 0;", "\tak_thread(late, 0);\n\treturn 0;", 1))
    start = len(guest.log.read_bytes())
    check(tool("try_driver", driver="late", device=edu[1]).startswith("done"), "the driver was refused")
    again("late", start)

    # While it goes
    write("leaving", good.replace("\tak_unmap((void *)regs, 4096);\n\treturn 0;", f"\t{CRASH}\n\treturn 0;"))
    check(tool("try_driver", driver="leaving", device=edu[0]).startswith("done"), "the driver was refused")
    wait("leaving", "running")
    start = len(guest.log.read_bytes())
    tool("unload", driver="leaving")
    again("leaving", start)

    # It never comes back from its start. The developer restarts the computer.
    write("hanging", DRIVER.replace("CRASH", 'for (;;) __asm__ volatile("pause");'))
    check(tool("try_driver", driver="hanging", device=edu[0]).startswith("done"), "the driver was refused")
    wait("hanging", "starting")
    check("still starting" in tool("try_driver", driver="error", device=edu[1]), "another driver beside it")
    tool("unload", driver="hanging")
    start = len(guest.log.read_bytes())
    check(tool("restart") == "done", "no restart")
    again(None, start)
    check(tool("try_driver", driver="error", device=edu[0]).startswith("done"), "no driver after all that")
    wait("error", "running")


def done(guest, qmp, desk, folder):
    """The person chooses a network, sees the results and confirms them."""
    ticket, tool, edu = connect(guest, qmp, desk, folder, "done")
    check("nobody was asked" in tool("wifi", ask=False), "asked already")
    with pointer(guest, qmp) as mouse:
        def click(place):
            mouse(place, "left-down", "left-up", (804, 700))
            time.sleep(.6)

        def network(secret):
            click(NETWORKS)
            guest.key("down")
            guest.key("ret")
            time.sleep(.5)
            guest.screenshot("network-chosen")
            click(SECRET)
            guest.text(secret)
            click(PRIMARY)

        check(tool("wifi", ask=True) == "done", "not asked")
        guest.wait(rb"ASSIST Wireless", 20)
        time.sleep(3)
        guest.screenshot("networks")
        check("not decided" in tool("wifi", ask=False), "decided already")
        network("wrong password")
        until("no failure", lambda: "last try failed" in tool("wifi", ask=False))
        time.sleep(1)
        guest.screenshot("refused")
        click(SECRET)
        guest.text("open sesame")
        click(PRIMARY)
        until("not connected", lambda: "connected" in tool("wifi", ask=False))
        guest.screenshot("joined")
        # The kernel allows the visit to leave a wireless network, but not to
        # switch the adapter off. The desk does not learn the name.
        serial = guest.log.read_bytes()
        check(serial.count(b"RADIO joins Studio now, leaves true, adapter off 4294967295") == 2, "other rights")
        check(b"sesame" not in serial and b"wrong password" not in serial, "a password was printed")
        said = tool("log")
        check("RADIO joins" in said, "the messages are not sent")
        for private in ("Studio", "Guest", "Campus", "sesame", "wrong password"):
            check(private not in said, f"{private} was sent")
        guest.wait(rb"ASSIST Visit\(Looking", 20)
        check(tool("wifi", ask=True) == "done", "not asked again")
        guest.wait(rb"ASSIST Wireless", 20)
        time.sleep(1)
        click(SECOND)
        until("not put off", lambda: "does not want" in tool("wifi", ask=False) or "connected" in tool("wifi", ask=False))

        # Without a network the window offers the wireless ones.
        guest.send("set_link n0 off")
        guest.wait(rb"ASSIST Interrupted", 150)
        time.sleep(1)
        guest.screenshot("interrupted")
        click(SECOND)
        guest.wait(rb"ASSIST Wireless", 20)
        time.sleep(4)
        guest.send("set_link n0 on")
        until("not connected again", lambda: "1234:11e8" in tool("devices"), 150)

        check("Still open" in tool("say", phase="finished"), "finished too early")
        for n, line in enumerate(l for l in tool("work").splitlines() if "OPEN" in l):
            state = ("works", "given-up")[n % 2]
            check(tool("decide", device=line.split(" | ")[0], state=state, text="As a test of the results.") == "done", "not decided")
        check(tool("say", phase="finished") == "done", "not finished")
        guest.wait(rb"ASSIST Finished", 20)
        time.sleep(1)
        guest.screenshot("results")
    # They stay after the power was cut.
    start = len(guest.log.read_bytes())
    cut(qmp)
    until("does not go on", lambda: b"driver visit: goes on" in guest.log.read_bytes()[start:], 90)
    until("no results after the start", lambda: b"ASSIST Finished" in guest.log.read_bytes()[start:] or "no driver loaded" in tool("status"), 120)
    time.sleep(8)
    guest.screenshot("results-again")
    with pointer(guest, qmp) as mouse:
        mouse(PRIMARY, "left-down", "left-up")
        time.sleep(1)
    until("the desk does not know the end", lambda: state_of(desk)["over"] == "ended there")
    guest.wait(rb"driver visit: over", 40)
    start = len(guest.log.read_bytes())
    starts(guest)
    guest.wait_login_ready()
    check(b"goes on" not in guest.log.read_bytes()[start:], "the visit goes on")


def over(guest, qmp, desk, folder, case, started, command):
    """A visit ends while a driver runs: it goes, and the sign-in follows."""
    ticket, tool, edu = connect(guest, qmp, desk, folder, case)
    check(tool("write_source", driver=case, file="driver.c", text=DRIVER.replace("CRASH", "")) == "written", "not written")
    check(tool("try_driver", driver=case, device=edu[0]).startswith("done"), "the driver was refused")
    until("not running", lambda: f"{case}\trunning" in tool("status"))
    if case == "here":
        with pointer(guest, qmp) as mouse:
            mouse(PRIMARY, "left-down", "left-up")
        guest.wait(rb"driver visit: over", 40)
        until("the desk does not know the end", lambda: state_of(desk)["over"] == "ended there")
    else:
        # The desk starts again with a ticket that has half a minute left.
        started[-1].kill()
        started[-1].wait()
        file = folder / "tickets" / f"{ticket['id']}.json"
        saved = json.loads(file.read_text())
        saved["until"] = int(time.time() * 1000) + 30_000
        file.write_text(json.dumps(saved))
        process, desk = program(*command)
        started.append(process)
        until("not connected again", lambda: state_of(desk)["connected"], 25)
        check(b"driver visit: over" not in guest.log.read_bytes(), "over too early")
        guest.wait(rb"driver visit: over", 60)
        until("the desk does not know why", lambda: state_of(desk)["over"] == "time")
    log = guest.log.read_bytes()
    check(f"Module {case}: unloaded".encode() in log, "the driver is still there")
    check(b"a driver stays" not in log, "it did not go")
    guest.key("alt-f4")
    guest.wait_login_ready()
    start = len(guest.log.read_bytes())
    cut(qmp)
    starts(guest)
    guest.wait_login_ready()
    check(b"goes on" not in guest.log.read_bytes()[start:], "the visit goes on")


def ending(guest, qmp, desk, folder, case):
    ticket, tool, edu = connect(guest, qmp, desk, folder, case)
    text = DRIVER.replace("CRASH", "ak_sleep_us(5000000);" if case == "starting" else "")
    if case == "stays":
        text = text.replace("	ak_unmap((void *)regs, 4096);\n	return 0;", "	return -1;")
    check(tool("write_source", driver=case, file="driver.c", text=text) == "written", "not written")
    check(tool("try_driver", driver=case, device=edu[0]).startswith("done"), "the driver was refused")
    state = "starting" if case == "starting" else "running"
    until(f"not {state}", lambda: f"{case}\t{state}" in tool("status"))
    post(desk, "/api/end", {"id": ticket["id"]}, X_Assist_Page="1")
    guest.wait(rb"driver visit: over", 40)
    guest.key("alt-f4")  # so that the desktop goes on without the restart that the window offers
    start = len(guest.log.read_bytes())
    if case == "starting":
        guest.wait_login_ready()
        log = guest.log.read_bytes()
        check(0 < log.find(b"Module starting: unloaded") < log.rfind(b"spawning login"), "the sign-in came before the driver was gone")
        check(b"a driver stays" not in log, "it did not go")
    else:
        guest.wait(rb"reboot requested", 40)
        log = guest.log.read_bytes()
        check(b"a driver stays, the computer has to restart" in log and b"spawning login" not in log[start:], "a sign-in with the driver")
        starts(guest)
        guest.wait_login_ready()
        check(b"goes on" not in guest.log.read_bytes()[start:], "the visit goes on")


def exercise(guest, qmp, desk, folder):
    ticket, tool, edu = connect(guest, qmp, desk, folder, "main")
    devices = tool("devices")
    check(edu[0] in tool("work"), "not on the list")
    check("anyos_module_init" in tool("reference", path="drivers/module/include/anyos_module.h"), "no header")

    def write(name, crash=""):
        check(tool("write_source", driver=name, file="driver.c", text=DRIVER.replace("CRASH", crash)) == "written", "not written")

    def state(name, wanted):
        until(f"{name} is not {wanted}", lambda: f"{name}\t{wanted}" in tool("status"))

    write("first")
    check("not allowed" in tool("try_driver", driver="first", device=edu[0]), "a driver without the developer")
    post(desk, "/api/drivers", {"id": ticket["id"], "allowed": True}, X_Assist_Page="1")
    check(tool("try_driver", driver="first", device=edu[0]).startswith("done"), "the first driver was refused")
    state("first", "running")
    check("the device answers" in tool("status"), "nothing was printed")
    write("second", DMA)
    check("another driver is loaded for this device" in tool("try_driver", driver="second", device=edu[0]), "two drivers for a device")
    check(tool("try_driver", driver="second", device=edu[1]).startswith("done"), "the second driver was refused")
    state("second", "running")
    state("first", "running")
    check(tool("unload", driver="first") == "done", "the first driver stays")
    check("first\trunning" not in tool("status"), "the first driver runs")
    disk = next(line.split()[0] for line in devices.splitlines() if " 0106" in line)
    check("kind of device" in tool("try_driver", driver="first", device=disk), "a driver for a disk")

    write("crashing", CRASH)
    tool("try_driver", driver="crashing", device=edu[0])
    guest.wait(rb"driver visit: the computer stopped and starts again", 30)
    time.sleep(3)
    guest.screenshot("stopped")
    # Without a key in the menu, as on the tester's computer. Programs print
    # nothing on the serial port then.
    guest.wait(rb"driver visit: goes on, 4 more restarts", 90)

    def visit():
        with urllib.request.urlopen(desk + "/api/state", timeout=10) as answer:
            return json.load(answer)["visits"][0]

    until("not connected again", lambda: visit()["connected"] and visit()["crashed"] == "crashing", 90)
    check("no driver loaded" in tool("status"), "a driver came back by itself")
    tool("devices")
    check(tool("try_driver", driver="second", device=edu[1]).startswith("done"), "no driver after the crash")
    state("second", "running")
    check("OPEN" in tool("work"), "the list is gone")


def main():
    cli = parser()
    cli.add_argument("--key", type=Path, required=True)
    cli.add_argument("--case", choices=("main", "starting", "stays", "here", "time", "done", "faults", "power"), default="main")
    args = cli.parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    args.adjust_qemu = lambda cmd: [*(c for c in cmd if c != "-no-reboot"), "-device", "edu", "-device", "edu"]
    # The path of a socket has to be short.
    with tempfile.TemporaryDirectory(dir="/tmp") as short:
        signer, line = program(SIGNER, "--key", args.key, "--project", SOURCE, "--socket", Path(short) / "s", "--work", out / "signer")
        try:
            check(line == "ready", "no signer")
            more, started = ("--signer", Path(short) / "s", "--project", SOURCE), []
            with developer(out / "desk", more=more, started=started) as desk:
                command = started[-1].args
                qmp = str(out / "qmp")
                with boot(args, args.image, qmp=qmp, online=True, standard_user=True, fresh=True) as guest:
                    try:
                        if args.case == "main":
                            exercise(guest, qmp, desk, out / "desk")
                        elif args.case == "power":
                            power(guest, qmp, desk, out / "desk")
                        elif args.case == "faults":
                            faults(guest, qmp, desk, out / "desk")
                        elif args.case == "done":
                            done(guest, qmp, desk, out / "desk")
                        elif args.case in ("here", "time"):
                            over(guest, qmp, desk, out / "desk", args.case, started, command)
                        else:
                            ending(guest, qmp, desk, out / "desk", args.case)
                    except Exception:
                        guest.screenshot("failed")
                        raise
        finally:
            signer.kill()
            signer.wait()
    print("PASS")


if __name__ == "__main__":
    main()
