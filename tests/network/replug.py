"""Pull an adapter out of its slot and put it back, and check that the network
comes back each time without help.

    python3 tests/network/replug.py [--build build/common-base/clean]
        [--kernel anyos_kernel.elf] [--nic igb] [--rounds 5]
        [--windows third_party/virtio-win/netkvm [--switch]]

With --switch the Windows driver and the one of anyOS take turns.
"""

from http.server import ThreadingHTTPServer
from pathlib import Path
import re
import tempfile
import threading
import time

from download import measure
from probe_disk import Files, make_disk, probe_parser


def main():
    parser = probe_parser(__doc__)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--switch", action="store_true")
    args = parser.parse_args()
    if args.switch and not args.windows:
        parser.error("--switch needs --windows")
    work = Path(tempfile.mkdtemp(prefix=f"replug-{args.nic}-", dir=args.work))
    print("Logs in", work, flush=True)

    def works(guest, what):
        """The adapter needs an address first."""
        for attempt in range(8):
            rows = re.findall(rb"SOAK round=\d+ pause=\d+ err=(\d)", guest.command("netsoak", timeout=120))
            if rows and set(rows) == {b"0"}:
                print(f"{what}: works, attempt {attempt + 1}", flush=True)
                return
            time.sleep(3)
        raise SystemExit(f"{args.nic}: no network {what}")

    def rounds(guest):
        works(guest, "after the start")
        chosen, away = "/System/Drivers/nt/test", "/System/Drivers/test"
        for n in range(1, args.rounds + 1):
            guest.send("device_del nic")
            guest.wait(rb"PCI: [0-9a-f]{4}:[0-9a-f]{4} removed", 60)
            windows = bool(args.windows) and not (args.switch and n % 2)
            if args.switch:
                guest.command(f"mv {away} {chosen}" if windows else f"mv {chosen} {away}")
            time.sleep(3)
            guest.send(f"device_add {args.nic},netdev=n0,id=nic,bus=socket0")
            guest.wait(rb"PCI: [0-9a-f]{4}:[0-9a-f]{4} plugged in", 60)
            works(guest, f"after replug {n}")
            log = (work / "guest.serial").read_bytes().rpartition(b" plugged in")[2]
            if windows != (b"NT driver: network adapter ready" in log):
                raise SystemExit(f"{args.nic}: the wrong driver serves the adapter after replug {n}")

    with ThreadingHTTPServer(("127.0.0.1", 0), Files) as server:
        # One round of traffic each time
        disk = make_disk(args, work, Path(__file__).with_name("soak.c"), "netsoak",
                         SERVER_PORT=server.server_port, SECONDS=1)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            measure(args, disk, "netsoak", timeout=120, during=rounds, slot=True)
        finally:
            server.shutdown()
            disk.unlink()
    print(f"{args.nic}: works after {args.rounds} replugs")


if __name__ == "__main__":
    main()
