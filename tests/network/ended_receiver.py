"""End programs while they receive, and check that the network goes on.

    python3 tests/network/ended_receiver.py [--build build/common-base/clean]
        [--kernel anyos_kernel.elf] [--nic e1000] [--rounds 500]
"""

from http.server import ThreadingHTTPServer
from pathlib import Path
import tempfile
import threading

from download import REPO, guest_parser, measure
from probe_disk import Files, make_disk


def main():
    parser = guest_parser(__doc__)
    parser.set_defaults(build=REPO / "build/common-base/clean")
    parser.add_argument("--rounds", type=int, default=500)
    parser.add_argument("--work", type=Path, default=REPO / "build")
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="ended-receiver-", dir=args.work))
    print("Logs in", work, flush=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), Files) as server:
        disk = make_disk(args, work, Path(__file__).with_suffix(".c"), "endedrecv",
                         SERVER_PORT=server.server_port, ROUNDS=args.rounds, CHILDREN=4)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            measure(args, disk, "endedrecv", timeout=args.rounds + 120)
        finally:
            server.shutdown()
            disk.unlink()
            log = (work / "guest.serial").read_bytes()
            rows = [line for line in log.decode(errors="replace").splitlines() if "ENDED" in line]
            taken = log.count(b"a program ended while it received")
            print(f"{args.nic}: {rows[-1] if rows else 'no result'}, taken back {taken} times", flush=True)


if __name__ == "__main__":
    main()
