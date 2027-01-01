#!/usr/bin/env python3
"""Sleep and wake up many times while files are written and checked, and load
a page after each time. Shows how long both ways take.

  python3 tests/power/sleep_soak.py --image build/anyos-uefi.img --output build/power/soak

--light takes the sleep that leaves the devices on. --early presses a key while
the computer is still going to sleep: it has to wake up at once.
--between KERNEL.elf wakes it at two exact places with GDB: while the firmware
prepares, and right before the other processors stop.
--nic MODEL takes another network card of QEMU. --load receives all the time, so
the computer goes to sleep in the middle of it.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import base64
import re
import socket
import subprocess
import sys
import threading
import time

sys.path[:0] = [str(Path(__file__).parents[1] / name) for name in ("assist", "compat")]
from window import boot, check, parser

# push rax; the call for sleep (726, 3); exit
SOURCE = bytes.fromhex("5048c7c0d602000048c7c3030000004d31d20f0548c7c0010000004831db0f05")
# One run after the other: two at once would disturb each other's files.
WRITER = "vfsstress --profile quick --serial-log\n"
UNIT = """/tmp/s
sleep 2
curl -o /tmp/n http://10.0.2.2:{}/
sleep 2
"""
TROUBLE = rb"panic|\[FAIL\]|did not come back|did not stop"
# Free space that changed while it was counted: the loaded page replaces a file
# on the same disk. Listed on their own, all other failures count.
COUNTED = re.compile(
    rb"\s*\[FAIL\] (enospc accounting +statfs-free-(did-not-recover|increased-while-filling)"
    rb"|enospc dir growth +dir-statfs-(free-increased|no-reclaim)"
    rb"|statfs accounting +free-(increased|decreased)-after-(write|unlink|truncate)) \{\d+ms\}\s*")
PLACES = (
    ("anyos_sleep_prepare", b"it was woken while the firmware prepared"),
    ("s3::enter", b"it was woken at the last moment"),
)
# Its own name keeps it apart from the page in the log.
LOAD = "/tmp/load -s -m 4 -o /dev/null http://10.0.2.2:{}/load\nsleep 1\n"
loads = []
# When the last part of the constant transfer went out
flow = [0.0]


class Page(BaseHTTPRequestHandler):
    def stream(self):
        self.send_response(200)
        self.end_headers()
        try:
            while True:
                self.wfile.write(bytes(1 << 16))
                flow[0] = time.monotonic()
                time.sleep(.01)
        except OSError:
            pass  # the guest sleeps, or its four seconds are over

    def do_GET(self):
        if self.path == "/load":
            return self.stream()
        began = time.monotonic()
        body = b"anyos" * 400_000
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
            loads.append(self.path)
            print(f"page {len(loads)} handed out after {time.monotonic() - began:.1f} s", flush=True)
        except OSError as error:
            print("page broken off:", error, flush=True)

    def log_message(self, *_):
        pass


def until(what, done, seconds=60):
    start = time.monotonic()
    while not done():
        check(time.monotonic() < start + seconds, what)
        time.sleep(.05)
    return time.monotonic() - start


def put(guest, name, data):
    text = base64.b64encode(data).decode()
    for at in range(0, len(text), 36):
        guest.enter(f"echo {text[at:at + 36]} {'>>' if at else '>'} /tmp/x.b64")
        time.sleep(.1)
    guest.enter(f"base64 -d /tmp/x.b64 > /tmp/{name}")
    time.sleep(.3)


def judge(text):
    """The excused lines, and what is wrong with the log. Every finished run of
    vfsstress has to name exactly as many failures as were excused in it."""
    lines = text.splitlines()
    excused = [line for line in lines if COUNTED.fullmatch(line)]
    wrong = [line.decode(errors="replace") for line in lines if re.search(TROUBLE, line) and not COUNTED.fullmatch(line)]
    runs = text.split(b"=== Zusammenfassung ===")
    for number, (run, summary) in enumerate(zip(runs, runs[1:]), 1):
        known = sum(bool(COUNTED.fullmatch(line)) for line in run.splitlines())
        stated = re.findall(rb"(?:Fehler|Ergebnis): +(\w+)", summary)
        if stated != [b"%d" % known, b"FAIL" if known else b"PASS"]:
            wrong.append(f"run {number}: {known} excused, but it states {stated}")
    if re.search(rb"Ergebnis: ", runs[0]):
        wrong.append("a result without a summary")
    if len(runs) < 2:
        wrong.append("no run of vfsstress was finished")
    return excused, wrong


def pages(text):
    """How many pages the guest has loaded without an error"""
    return sum(bool(re.search(rb"exit: tid=" + tid + rb" parent=\d+ code=0 ", text))
               for tid in re.findall(rb"bin/curl' -> T(\d+) ", text))


def symbols(kernel):
    """Addresses of the places and of the flag that `wake` sets"""
    listed = subprocess.run(["nm", "-C", kernel], check=True, capture_output=True, text=True).stdout
    def find(name):
        found = {line.split()[0] for line in listed.splitlines() if re.search(rf"[ :]{re.escape(name)}(::h[0-9a-f]+)?$", line)}
        check(len(found) == 1, f"{name} is {len(found)} times in the kernel")
        return found.pop()
    return [find(name) for name, _ in PLACES], find("acpi_pm::sleep::WOKEN")


def wake_at(port, place, flag):
    """Set the flag when the kernel gets there, as an interrupt would."""
    return subprocess.Popen(
        ["gdb", "-nx", "-batch", "-ex", "set debuginfod enabled off", "-ex", "set architecture i386:x86-64",
         "-ex", f"target remote 127.0.0.1:{port}", "-ex", f"hbreak *0x{place}", "-ex", "continue",
         "-ex", f"set {{char}}0x{flag} = 1", "-ex", "delete", "-ex", "detach"],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)


def main():
    cli = parser()
    cli.add_argument("--rounds", type=int, default=20)
    cli.add_argument("--light", action="store_true")
    cli.add_argument("--early", action="store_true")
    cli.add_argument("--between", type=Path)
    cli.add_argument("--nic", default="virtio-net-pci")
    cli.add_argument("--load", action="store_true")
    args = cli.parse_args()
    places, flag = symbols(args.between) if args.between else ([], None)
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    debug = ["-gdb", f"tcp:127.0.0.1:{port}"] if places else []
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    web = ThreadingHTTPServer(("127.0.0.1", 0), Page)
    threading.Thread(target=web.serve_forever, daemon=True).start()
    def card(cmd):
        check("virtio-net-pci,netdev=n0" in cmd, "QEMU gets its network card in another way now")
        return [f"{args.nic},netdev=n0" if part == "virtio-net-pci,netdev=n0" else part for part in cmd]

    args.adjust_qemu = lambda cmd: [*card(cmd), "-machine", "q35", "-global", f"ICH9-LPC.disable_s3={int(args.light)}", *debug]
    with boot(args, args.image, online=True) as guest:
        guest.open_terminal()
        put(guest, "s", SOURCE)
        guest.enter("chmod 755 /tmp/s")
        put(guest, "w", WRITER.encode())
        put(guest, "u", UNIT.format(web.server_port).encode())
        # The session is locked after the first time, so everything is in one script.
        guest.enter("cat " + " ".join(["/tmp/u"] * 5) + " > /tmp/five")
        time.sleep(.5)
        guest.enter("cat " + " ".join(["/tmp/five"] * -(-args.rounds // 5)) + " > /tmp/all")
        time.sleep(.5)
        guest.enter("cat " + " ".join(["/tmp/w"] * 20) + " > /tmp/writers")
        time.sleep(.5)
        if args.load:
            put(guest, "l", LOAD.format(web.server_port).encode())
            guest.enter("cp /System/bin/curl /tmp/load")
            time.sleep(1)
            guest.enter("cat " + " ".join(["/tmp/l"] * 20) + " > /tmp/l20")
            time.sleep(.5)
            guest.enter("cat " + " ".join(["/tmp/l20"] * 20) + " > /tmp/l400")
            time.sleep(.5)
            guest.enter("sh /tmp/l400 &")
            until("nothing is received", lambda: flow[0])
        guest.enter("sh /tmp/writers &")
        guest.enter("sh /tmp/all")
        waker = wake_at(port, places[0], flag) if places else None
        seen = lambda text: guest.log.read_bytes().count(text)
        suspended = lambda: b"suspended" in guest.send("info status")
        down, up, busy = [], [], 0
        for n in range(1, args.rounds + 1):
            until(f"round {n}: does not go to sleep", lambda: seen(b"[sleep] going to sleep") >= n)
            busy += time.monotonic() - flow[0] < 1
            awake = lambda: seen(b"[sleep] awake after") >= n
            if places:
                kind = (n - 1) % len(PLACES)

                def ended():
                    check(not suspended(), f"round {n}: woken in {PLACES[kind][0]}, but it sleeps")
                    return awake()
                up.append(until(f"round {n}: does not wake up", ended))
                said = waker.communicate(timeout=20)[0]
                check("Breakpoint 1," in said, f"round {n}: GDB did not stop there:\n{said}")
                check(seen(PLACES[kind][1]) == (n + len(PLACES) - 1 - kind) // len(PLACES), f"round {n}: another reason")
                print(f"round {n}: woken in {PLACES[kind][0]}, did not sleep", flush=True)
                if n < args.rounds:
                    waker = wake_at(port, places[n % len(PLACES)], flag)
            elif args.early:
                # At once: a moment later the key would wake it from sleep.
                guest.send("sendkey a")

                def ended():
                    check(not suspended(), f"round {n}: a key was ignored, and it sleeps")
                    return awake()
                up.append(until(f"round {n}: does not wake up", ended))
            else:
                if args.light:
                    time.sleep(6)
                else:
                    down.append(until(f"round {n}: never asleep", suspended))
                    time.sleep(1)
                guest.send("sendkey a" if args.light else "system_wakeup")
                up.append(until(f"round {n}: does not wake up", awake))
            try:
                page = until(f"round {n}: no network", lambda: len(loads) >= n and pages(guest.log.read_bytes()) >= n)
            except RuntimeError:
                # Who has the data: the test, QEMU or the guest?
                print(f"{len(loads)} pages handed out, last part of the constant transfer "
                      f"{time.monotonic() - flow[0]:.1f} s ago")
                print(guest.send("info usernet").decode(errors="replace"), flush=True)
                raise
            print(f"round {n}: awake after {up[-1]:.2f} s, page after {page:.2f} s more", flush=True)
        for name, times in (("asleep", down), ("awake", up)):
            if times:
                print(f"{name}: middle {sorted(times)[len(times) // 2]:.2f} s, longest {max(times):.2f} s")
        time.sleep(8)
        guest.screenshot("end")
        text = guest.log.read_bytes()
        excused, wrong = judge(text)
        print(*wrong[:10], sep="\n")
        print(f"{len(excused)} counts of free space were disturbed", *excused, sep="\n")
        check(not wrong, f"{len(wrong)} messages about trouble")
        if args.load:
            print(f"{busy} of {args.rounds} times it went to sleep while it received")
            check(2 * busy >= args.rounds, "it seldom received when it went to sleep")
        check(args.early or places or (b"devices stay on" in text) == args.light, "it was the other kind of sleep")
    print("PASS")


if __name__ == "__main__":
    main()
