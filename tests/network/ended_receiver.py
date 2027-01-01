"""End programs while they receive, and check that the network goes on.

    python3 tests/network/ended_receiver.py [--build build/common-base/clean]
        [--kernel anyos_kernel.elf] [--nic e1000] [--rounds 500]
"""

from http.server import ThreadingHTTPServer
from pathlib import Path
import re
import tempfile
import threading

from download import measure
from probe_disk import Files, check_driver, make_disk, probe_parser


def main():
    parser = probe_parser(__doc__)
    parser.add_argument("--rounds", type=int, default=500)
    args = parser.parse_args()
    if not 1 <= args.rounds <= 99999:
        parser.error("--rounds must fit the five-digit report and be positive")
    work = Path(tempfile.mkdtemp(prefix="ended-receiver-", dir=args.work))
    print("Logs in", work, flush=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), Files) as server:
        disk = make_disk(args, work, Path(__file__).with_suffix(".c"), "endedrecv",
                         SERVER_PORT=server.server_port, ROUNDS=args.rounds, CHILDREN=4)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            out = measure(args, disk, "endedrecv", timeout=args.rounds + 120)
        finally:
            server.shutdown()
            disk.unlink()
            log = (work / "guest.serial").read_bytes()
            rows = [line for line in log.decode(errors="replace").splitlines() if "ENDED" in line]
            taken = log.count(b"a program ended while it received")
            print(f"{args.nic}: {rows[-1] if rows else 'no result'}, taken back {taken} times", flush=True)
    check_driver(args, work)
    retries = check_rounds(out, args.rounds)
    print(f"{args.nic}: {len(retries)} second attempts (round, first error): {retries}")


def check_rounds(out, rounds):
    """Check all milestones from this invocation, even after a shell retry."""
    rows = re.findall(rb"ENDED (\d{5}) (\S+)", out)
    if len(rows) != out.count(b"ENDED "):
        raise SystemExit("Malformed receiver report")
    if not rows or rows[-1][1] != b"redo":
        raise SystemExit("Missing final receiver retry count")
    total = int(rows.pop()[0])
    expected = [*range(100, rounds, 100), rounds]
    retries, milestones = [], []
    previous = (0, True)
    for number, result in rows:
        turn = int(number)
        # A retry may immediately precede the same round's milestone.
        event = (turn, result == b"good")
        if event <= previous or turn > rounds:
            raise SystemExit("Out-of-order receiver report")
        previous = event
        if result == b"good":
            milestones.append(turn)
        elif re.fullmatch(rb"try[1-6]", result):
            retries.append((turn, int(result[-1:])))
        else:
            raise SystemExit(f"Receiver test failed in round {turn}")
    if milestones != expected:
        raise SystemExit("Missing or repeated receiver progress report")
    if total != len(retries):
        raise SystemExit("Guest retry count differs from the individual reports")
    return retries


if __name__ == "__main__":
    main()
