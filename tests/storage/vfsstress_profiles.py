"""Verify actual exFAT workload settings and results on a disposable anyOS overlay."""
import argparse
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from linux_gui import boot


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--base", type=Path, default=ROOT / "build/common-base/current")
    parser.add_argument("--binary", type=Path, help="override the guest vfsstress binary")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    base = args.base.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    disk = args.output / "vm.qcow2"
    files = [(args.binary.resolve(strict=True), "/System/bin/vfsstress")] if args.binary else []
    overlay(base, disk, files)
    with boot(args, disk, fresh=True, online=False) as guest:
        out = guest.command("vfsstress --thread-files 500", timeout=120)
        print(out.decode(errors="replace").strip()[-200:], flush=True)
        if b"thread-files PASS" not in out:
            raise RuntimeError("files of ended threads stay open")
        for flags, workers, size in [
            ("--profile quick --total-kb 8192 --workers 4", 4, 8192),
            ("--workers 4 --total-kb 8192 -p quick", 4, 8192),
            ("--profile quick", 2, 1024),
        ]:
            out = guest.command(f"vfsstress {flags} --json --serial", timeout=200)
            if b"unbekannte Option" in out:
                raise RuntimeError("child lost the worker batch argument")
            for name in ("parallel_read", "parallel_write"):
                marker = f'{{"type":"perf","test":"{name}"'.encode()
                record = next(json.loads(line.strip().removesuffix(b",")) for line in out.splitlines()
                              if line.strip().startswith(marker))
                if record["workers"] != workers:
                    raise RuntimeError(f"Unexpected {name} worker count for {flags}")
            result = next(json.loads(line) for line in out.splitlines()
                          if line.strip().startswith(b'{"type":"summary"'))
            print(result, flush=True)
            if (result["workers"], result["total_kb"], result["repeat"], result["ops"],
                    result["result"]) != (workers, size, 1, 32, "PASS"):
                raise RuntimeError(f"Unexpected workload or failure for {flags}")


if __name__ == "__main__":
    main()
