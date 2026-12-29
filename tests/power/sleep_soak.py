#!/usr/bin/env python3
"""Sleep and wake up many times while files are written and checked, and load
a page after each time. Shows how long both ways take.

  python3 tests/power/sleep_soak.py --image build/anyos-uefi.img --output build/power/soak

--light takes the sleep that leaves the devices on. --early presses a key while
the computer is still going to sleep: it has to wake up at once.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import base64
import re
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
TROUBLE = rb"panic|\[FAIL\]|did not come back|did not stop|Ergebnis: FAIL"
loads = []


class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        body = b"anyos" * 400_000
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
            loads.append(self.path)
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


def main():
    cli = parser()
    cli.add_argument("--rounds", type=int, default=20)
    cli.add_argument("--light", action="store_true")
    cli.add_argument("--early", action="store_true")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    web = ThreadingHTTPServer(("127.0.0.1", 0), Page)
    threading.Thread(target=web.serve_forever, daemon=True).start()
    args.adjust_qemu = lambda cmd: [*cmd, "-machine", "q35", "-global", f"ICH9-LPC.disable_s3={int(args.light)}"]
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
        guest.enter("sh /tmp/writers &")
        guest.enter("sh /tmp/all")
        seen = lambda text: guest.log.read_bytes().count(text)
        suspended = lambda: b"suspended" in guest.send("info status")
        down, up = [], []
        for n in range(1, args.rounds + 1):
            until(f"round {n}: does not go to sleep", lambda: seen(b"[sleep] going to sleep") >= n)
            awake = lambda: seen(b"[sleep] awake after") >= n
            if args.early:
                # At once: a moment later the key would wake it from sleep.
                guest.send("sendkey a")

                def ended():
                    check(not suspended(), f"round {n}: a key was ignored, and it sleeps")
                    return awake()
                up.append(until(f"round {n}: does not wake up", ended))
                continue
            if args.light:
                time.sleep(6)
            else:
                down.append(until(f"round {n}: never asleep", suspended))
                time.sleep(1)
            guest.send("sendkey a" if args.light else "system_wakeup")
            up.append(until(f"round {n}: does not wake up", awake))
            page = until(f"round {n}: no network", lambda: len(loads) >= n)
            print(f"round {n}: awake after {up[-1]:.2f} s, page after {page:.2f} s more", flush=True)
        for name, times in (("asleep", down), ("awake", up)):
            if times:
                print(f"{name}: middle {sorted(times)[len(times) // 2]:.2f} s, longest {max(times):.2f} s")
        time.sleep(8)
        guest.screenshot("end")
        text = guest.log.read_bytes()
        trouble = [line.decode(errors="replace") for line in text.splitlines() if re.search(TROUBLE, line)]
        print(*trouble[:10], sep="\n")
        check(not trouble, f"{len(trouble)} messages about trouble")
        check(b"begin full-suite" in text, "no files were written")
        check(args.early or (b"devices stay on" in text) == args.light, "it was the other kind of sleep")
    print("PASS")


if __name__ == "__main__":
    main()
