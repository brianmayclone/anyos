"""Check in a VM who may change the network configuration.

    python3 tests/network/config_rights.py [--kernel anyos_kernel.elf]
        [--build build/common-base/clean] [--nic e1000]
"""

from pathlib import Path
import tempfile

from download import measure
from probe_disk import make_disk, probe_parser

# Operations of SYS_NET_CONFIG, and 142 for SYS_NET_DHCP
CALLS = ["001", "036", "040", "142"]


def main():
    args = probe_parser(__doc__).parse_args()
    work = Path(tempfile.mkdtemp(prefix="config-rights-", dir=args.work))
    print("Logs in", work, flush=True)
    disk = make_disk(args, work, Path(__file__).with_suffix(".c"), "configrights")
    try:
        measure(args, disk, "configrights", timeout=60)
    finally:
        disk.unlink()
    log = (work / "guest.serial").read_text(errors="replace")
    rows = [line[line.index("RIGHTS"):] for line in log.splitlines() if "RIGHTS" in line]
    print(*rows, sep="\n", flush=True)
    expected = [f"RIGHTS root {c} passed" for c in CALLS] + [f"RIGHTS user {c} denied" for c in CALLS]
    if rows != expected:
        raise SystemExit("Not as expected")
    print("PASS")


if __name__ == "__main__":
    main()
