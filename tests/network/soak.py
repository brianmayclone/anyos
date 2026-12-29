"""Traffic and silence in turns on one adapter, 15 minutes unless told otherwise.

    python3 tests/network/soak.py [--build build/common-base/clean]
        [--kernel anyos_kernel.elf] [--nic e1000] [--seconds 900]
"""

from http.server import ThreadingHTTPServer
from pathlib import Path
import re
import tempfile
import threading

from download import REPO, guest_parser, measure
from probe_disk import Files, make_disk


def main():
    parser = guest_parser(__doc__)
    parser.set_defaults(build=REPO / "build/common-base/clean")
    parser.add_argument("--seconds", type=int, default=900)
    parser.add_argument("--work", type=Path, default=REPO / "build")
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix=f"soak-{args.nic}-", dir=args.work))
    print("Logs in", work, flush=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), Files) as server:
        disk = make_disk(args, work, Path(__file__).with_suffix(".c"), "netsoak",
                         SERVER_PORT=server.server_port, SECONDS=args.seconds)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            out = measure(args, disk, "netsoak", timeout=args.seconds + 600)
        finally:
            server.shutdown()
            disk.unlink()
    rows = re.findall(rb"SOAK round=(\d+) pause=(\d+) err=(\d)", out)
    bad = [tuple(int(v) for v in row) for row in rows if row[2] != b"0"]
    print(f"{args.nic}: {len(rows) - 1} rounds, failed {bad}")
    if bad or not rows or rows[-1][0] != b"9999":
        raise SystemExit("The network did not last")


if __name__ == "__main__":
    main()
