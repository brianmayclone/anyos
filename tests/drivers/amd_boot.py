#!/usr/bin/env python3
"""Load the AMD module for the modelled Radeon of amd_gpu.py and look at its picture.

    python3 tests/drivers/amd_boot.py --module build/amdgpu/amdgpu.mod --output build/amd-boot

The copy of the module used here starts only the common part, the memory, the
interrupts and the display, and the processor writes the address tables. The settings of the driver are changed in the file.
"""
import argparse
import subprocess
import sys
import tempfile
from pathlib import Path

import amd_tables

HERE = Path(__file__).resolve().parent
SETTINGS = {"amdgpu_ip_block_mask": 0xF, "amdgpu_fw_load_type": 0, "amdgpu_dpm": 0,
            "amdgpu_vm_update_mode": 3}
DONE = r"picture: DP-1 \d+x\d+, 60 Hz wanted, result 0, (5\d|6\d) pictures in one second"


def prepare(module, target):
    """A copy with other settings, found through the symbols"""
    data = bytearray(module.read_bytes())
    sections = subprocess.run(["readelf", "-SW", module], check=True, capture_output=True, text=True).stdout
    start, offset = next((int(w[3], 16), int(w[4], 16)) for w in
                         (line.replace("[ ", "[").split() for line in sections.splitlines()) if w[1:2] == [".data"])
    symbols = subprocess.run(["nm", module], check=True, capture_output=True, text=True).stdout
    places = {w[2]: int(w[0], 16) for w in (line.split() for line in symbols.splitlines()) if len(w) == 3}
    for name, value in SETTINGS.items():
        at = places[name] - start + offset
        data[at:at + 4] = value.to_bytes(4, "little")
    target.write_bytes(data)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--build", type=Path, default=HERE.parents[1] / "build")
    p.add_argument("--module", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--expect", default=DONE)
    p.add_argument("--timeout", type=int, default=60)
    p.add_argument("--trace", action="store_true", help="write down every access to a register")
    args = p.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    picture = args.output / "picture.png"
    picture.unlink(missing_ok=True)
    with tempfile.TemporaryDirectory(prefix="anyos-amd-") as work:
        work = Path(work)
        prepare(args.module, work / "amdgpu.mod")
        (work / "dmub.bin").write_bytes(amd_tables.display_firmware())
        command = [sys.executable, HERE / "amd_gpu.py", "--socket", work / "gpu", "--picture", picture]
        if args.trace:
            command += ["--trace", args.output / "trace.txt"]
        with subprocess.Popen(command, stdout=subprocess.PIPE, text=True) as model:
            try:
                assert model.stdout.readline() == "ready\n"
                result = subprocess.run(
                    [sys.executable, HERE / "module_boot.py", "--build", args.build, "--module", work / "amdgpu.mod",
                     "--file", f"{work}/dmub.bin=System/Drivers/firmware/amdgpu/sienna_cichlid_dmcub.bin",
                     "--shared-memory", "--device",
                     '{"driver":"vfio-user-pci","socket":{"type":"unix","path":"%s"}}' % (work / "gpu"),
                     "--expect", args.expect, "--timeout", str(args.timeout), "--log", args.output / "boot.log"])
                said = model.communicate(timeout=20)[0]
            finally:
                model.kill()
    print(said, end="")
    good = result.returncode == 0 and "8 colours" not in said and "picture: 1920x1080" in said and picture.exists()
    print("AMD model:", "PASS" if good else "FAIL")
    return not good


if __name__ == "__main__":
    sys.exit(main())
