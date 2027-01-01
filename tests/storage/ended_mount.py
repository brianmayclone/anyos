"""End programs while they open a disc image, and check that images still open.

    python3 tests/storage/ended_mount.py [--build build/common-base/clean]
        [--kernel anyos_kernel.elf] [--rounds 200]
"""

from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "network"))
from download import measure
from probe_disk import make_disk, probe_parser


def image(work):
    """Many small files, so that reading the folders takes a while"""
    root, iso = work / "files", work / "ended.iso"
    for folder in range(40):
        (root / f"d{folder}").mkdir(parents=True)
        for name in range(100):
            (root / f"d{folder}/f{name}").write_bytes(b"x")
    subprocess.run(["xorriso", "-as", "mkisofs", "-quiet", "-J", "-R", "-o", iso, root], check=True)
    return iso


def main():
    parser = probe_parser(__doc__)
    parser.add_argument("--rounds", type=int, default=200)
    parser.add_argument("--wait", type=int, default=60, help="seconds until the first start has settled")
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="ended-mount-", dir=args.work))
    print("Logs in", work, flush=True)
    disk = make_disk(args, work, Path(__file__).with_suffix(".c"), "endedmount",
                     files=[(image(work), "/ended.iso")], ROUNDS=args.rounds, WAIT=args.wait)
    try:
        measure(args, disk, "endedmount", timeout=args.rounds * 3 + 300)
    finally:
        disk.unlink()
        log = (work / "guest.serial").read_text(errors="replace")
        print(*[line for line in log.splitlines() if line.startswith("MOUNT")] or ["no result"], sep="\n", flush=True)
        ended = log.count("ISO: the program ended while its image was read")
        print("ended while opening", ended, "times", flush=True)
    if not ended or "chld" in log:
        raise SystemExit("No program ended while it opened an image, or one could not open it")


if __name__ == "__main__":
    main()
