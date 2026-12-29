"""Addresses that end after 40 seconds, from a private server.

    python3 tests/network/dhcp_renewal.py --networkd FILE [--kernel anyos_kernel.elf]
        [--build build/common-base/clean] [--nic e1000]

The server confirms two renewals, then says nothing until the address ends,
gives a new one, and refuses the next renewal. The guest has to ask at the
right times and to answer pings whenever it has an address.
"""

from pathlib import Path
import socket
import struct
import sys
import tempfile
import threading
import time

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tests/drivers"))
from ethernet_peer import Peer, echo, ip_packet
from download import measure
from probe_disk import check_driver, make_disk, probe_parser

TIME = 40
DISCOVER, REQUEST = 1, 3
ACK, NAK = 5, 6


class Server(Peer):
    def __init__(self, sock):
        super().__init__(sock)
        # What happened, with the time since the last confirmation
        self.log, self.since, self.renewed, self.done = [], None, 0, False

    def note(self, what):
        after = time.monotonic() - self.since if self.since else 0
        self.log.append((what, after))
        print(f"{after:6.1f} s  {what}", flush=True)

    def answer(self, kind, client, broadcast):
        more = struct.pack("!BBI", 51, 4, TIME)
        if kind == DISCOVER:
            self.note("discover")
            return 2, more
        if kind != REQUEST:
            return None
        if client == bytes(4):
            self.note("new address")
        else:
            self.note("asks everybody" if broadcast else "asks its server")
            self.renewed += 1
            addresses = sum(what == "new address" for what, _ in self.log)
            if addresses == 1 and self.renewed > 2:
                return None
            if addresses == 2:
                return NAK, b""
        self.since = time.monotonic()
        self.done = sum(what == "new address" for what, _ in self.log) == 3
        return ACK, more

    def run(self):
        self.serve(lambda: self.done, 260)
        time.sleep(1)
        self.send(ip_packet(1, echo(8, 7)))
        self.serve(lambda: 7 in self.replies, 5)


def check(log):
    steps = [what for what, _ in log]
    first = steps.index("new address")
    steps, times = steps[first:], [after for _, after in log[first:]]
    ended = steps.index("discover")
    again = steps.index("new address", 1)
    assert steps[1:3] == ["asks its server"] * 2, steps
    assert all(TIME / 2 - 1 <= t <= TIME / 2 + 4 for t in times[1:3]), times
    silent = steps[3:ended]
    assert silent[0] == "asks its server" and silent[-1] == "asks everybody", steps
    assert TIME - 1 <= times[ended] <= TIME + 6, times
    rest = steps[again + 1:]
    assert rest[0] == "asks its server" and rest[1] == "discover" and rest[-1] == "new address", steps
    assert times[again + 2] - times[again + 1] <= 5, times


def main():
    parser = probe_parser(__doc__)
    parser.add_argument("--networkd", type=Path, required=True)
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="dhcp-renewal-", dir=args.work))
    print("Logs in", work, flush=True)
    disk = make_disk(args, work, REPO / "tests/network/ended_receiver.c", "unused",
                     files=[(args.networkd, "/System/bin/networkd")], SERVER_PORT=1, ROUNDS=1, CHILDREN=1)
    with socket.create_server(("127.0.0.1", 0)) as listener:
        state = {}

        def serve():
            try:
                state["server"] = server = Server(listener.accept()[0])
                server.run()
            except Exception as error:
                state["error"] = error

        thread = threading.Thread(target=serve, daemon=True)
        thread.start()
        try:
            measure(args, disk, "ifconfig", timeout=20, during=lambda _: thread.join(280),
                    network=f"socket,connect=127.0.0.1:{listener.getsockname()[1]}")
        finally:
            disk.unlink()
    if "error" in state or thread.is_alive():
        raise SystemExit(f"The guest did not follow: {state.get('error', 'no end')!r}")
    check(state["server"].log)
    check_driver(args, work)
    print("PASS renewed twice, asked everybody, ended in time, gave up a refused address")


if __name__ == "__main__":
    main()
