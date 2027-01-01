"""One private exFAT sample or paired throughput comparison for #3203.

For a shared baseline add its common-base/python to PYTHONPATH for FATtools.
Use one frozen probe and base, alternating before/after then after/before.
Supply the per-run JSON files to compare in chronological order. The candidate
must also return the first generation of every file after a cold boot.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
from statistics import median
import sys

ROOT = Path(__file__).resolve().parents[2]
KEYS = ("large1", "small1", "large2", "small2")


def parse(write, cold, role):
    warm = [b"VS3203 WARM files=1025"] if role == "after" else []
    if [line for line in write.splitlines() if line.startswith(b"VS3203 WARM")] != warm:
        raise ValueError("unexpected or incomplete warm history proof")
    expected = [b"VS3203 HISTORY_OK files=1025"] if role == "after" else []
    if [line for line in cold.splitlines() if line.startswith(b"VS3203 HISTORY")] != expected:
        raise ValueError("unexpected or incomplete cold history proof")
    rows = re.findall(rb"^VS3203 (large|small) ([12]) ms=(\d+)\r?$", write, re.M)
    keys = [(kind + generation).decode() for kind, generation, _ in rows]
    if tuple(keys) != KEYS or not all(int(row[2]) > 0 for row in rows):
        raise ValueError("missing, duplicated, reordered or zero duration")
    for marker, log in [(b"VS3203 WRITE_OK", write), (b"VS3203 COLD_OK", cold)]:
        if log.splitlines().count(marker) != 1:
            raise ValueError(f"missing or repeated {marker!r}")
    return dict(zip(keys, (int(row[2]) for row in rows)))


def ratios(records):
    if len(records) < 6 or len(records) % 2:
        raise ValueError("need at least three complete pairs")
    kernels, pairs = {}, []
    for index in range(0, len(records), 2):
        pair = records[index:index + 2]
        if index % 4:
            pair.reverse()
        for row, role in zip(pair, ("before", "after")):
            if row["role"] != role or row["kernel"] != kernels.setdefault(role, row["kernel"]):
                raise ValueError("expected alternating pairs with fixed kernels")
            if row.get("history_files") != (1025 if role == "after" else 0):
                raise ValueError("missing version verification")
            if any(row[k] != records[0][k] for k in ("base", "probe")):
                raise ValueError("cannot mix disks or probes")
            if any(type(row["ms"][k]) is not int or row["ms"][k] <= 0 for k in KEYS):
                raise ValueError("invalid duration")
        pairs.append({k: pair[0]["ms"][k] / pair[1]["ms"][k] for k in KEYS})
    return {k: median(p[k] for p in pairs) for k in KEYS}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def measure(args):
    sys.path.insert(0, str(ROOT / "tests/compat"))
    from common_base import overlay
    from guest_probe import build_probe
    from linux_gui import boot
    from overlay_files import inject_esp_kernel

    base = args.base.resolve(strict=True)
    manifest = json.loads((base / "manifest.json").read_text())
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    os.environ["CARGO_INCREMENTAL"] = "0"
    os.environ["CARGO_BUILD_JOBS"] = "4"
    tool = args.probe or build_probe(args.output, base / "buildsystem/anyelf",
                                     Path(__file__).with_suffix(".rs"), "versionspeed")
    args.persistent_overlay = True
    args.kernel = args.kernel.resolve(strict=True)
    report = dict(role=args.role, base=manifest, kernel=digest(args.kernel), probe=digest(tool))
    disk = args.output / "speed.qcow2"
    try:
        overlay(base, disk, [(tool.resolve(), "/System/bin/versionspeed"),
                             (args.kernel, "/System/kernel.bin")])
        inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel)
        logs = []
        commands = ("versionspeed enabled", "versionspeed history") if args.role == "after" else (
            "versionspeed", "versionspeed verify")
        for phase, command in zip(("write", "cold"), commands):
            with boot(args, disk, fresh=True, online=False) as guest:
                log = args.output / "verify.log"
                size = re.search(rb"Found kernel:.*?\(0x([0-9A-Fa-f]+) bytes\)", log.read_bytes())
                if not size or int(size[1], 16) != args.kernel.stat().st_size:
                    raise RuntimeError("unexpected kernel size")
                logs.append(guest.command(command, timeout=600, expected_status=0))
            log.rename(args.output / (phase + ".log"))
        report["ms"] = parse(*logs, args.role)
        report["history_files"] = 1025 if args.role == "after" else 0
    finally:
        disk.unlink(missing_ok=True)
    (args.output / "sample.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    run = modes.add_parser("measure")
    run.add_argument("--role", required=True, choices=["before", "after"])
    for option in ("base", "kernel", "output", "probe"):
        run.add_argument("--" + option, type=Path, required=option != "probe")
    run.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    run.add_argument("--qemu", default="qemu-system-x86_64")
    modes.add_parser("compare").add_argument("samples", type=Path, nargs="+")
    args = parser.parse_args()
    if args.mode == "measure":
        measure(args)
    else:
        if len({p.resolve() for p in args.samples}) != len(args.samples):
            raise SystemExit("repeated sample file")
        results = ratios([json.loads(path.read_text()) for path in args.samples])
        print("Median paired throughput after / before", results)
        if min(results.values()) < .97:
            raise SystemExit("throughput loss exceeds 3%")
