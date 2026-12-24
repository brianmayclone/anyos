#!/usr/bin/env python3
"""Load the AMD module for the modelled Radeon of amd_gpu.py and look at its picture.

    python3 tests/drivers/amd_boot.py --module build/amdgpu/amdgpu.mod --output build/amd-boot

The copy of the module used here starts only the common part, the memory, the
interrupts, the display and the copy engine, which also writes the address
tables. With --no-copy the processor writes them. The settings of the driver are
changed in the file.
"""
import argparse
import subprocess
import sys
import tempfile
from pathlib import Path

import amd_tables

HERE = Path(__file__).resolve().parent
SETTINGS = {"amdgpu_ip_block_mask": 0x2F, "amdgpu_fw_load_type": 0, "amdgpu_dpm": 0,
            "amdgpu_vm_update_mode": 0}
NO_COPY = {"amdgpu_ip_block_mask": 0xF, "amdgpu_vm_update_mode": 3}
DONE = r"picture: DP-1 \d+x\d+, 60 Hz wanted, result 0, (5\d|6\d) pictures in one second"


def prepare(module, target, settings=SETTINGS):
    """A copy with other settings, found through the symbols"""
    data = bytearray(module.read_bytes())
    sections = subprocess.run(["readelf", "-SW", module], check=True, capture_output=True, text=True).stdout
    start, offset = next((int(w[3], 16), int(w[4], 16)) for w in
                         (line.replace("[ ", "[").split() for line in sections.splitlines()) if w[1:2] == [".data"])
    symbols = subprocess.run(["nm", module], check=True, capture_output=True, text=True).stdout
    places = {w[2]: int(w[0], 16) for w in (line.split() for line in symbols.splitlines()) if len(w) == 3}
    for name, value in settings.items():
        at = places[name] - start + offset
        data[at:at + 4] = value.to_bytes(4, "little")
    target.write_bytes(data)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--build", type=Path, default=HERE.parents[1] / "build")
    p.add_argument("--module", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--expect", help="regular expression for success")
    p.add_argument("--timeout", type=int, default=60)
    p.add_argument("--no-copy", action="store_true", help="leave the copy engine out")
    p.add_argument("--client", type=Path, help="C file of a Linux program that uses the card")
    p.add_argument("--bits", default="64", choices=("32", "64"), help="word size of that program")
    p.add_argument("--trace", action="store_true", help="write down every access to a register")
    args = p.parse_args()
    expect = args.expect or (r"CLIENT (PASS|FAIL)" if args.client else DONE)
    args.output.mkdir(parents=True, exist_ok=True)
    picture = args.output / "picture.png"
    picture.unlink(missing_ok=True)
    with tempfile.TemporaryDirectory(prefix="anyos-amd-") as work:
        work = Path(work)
        prepare(args.module, work / "amdgpu.mod", SETTINGS | NO_COPY if args.no_copy else SETTINGS)
        (work / "sdma.bin").write_bytes(amd_tables.copy_firmware())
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
                     "--file", f"{work}/sdma.bin=System/Drivers/firmware/amdgpu/sienna_cichlid_sdma.bin",
                     *(["--client", args.client, "--bits", args.bits] if args.client else []),
                     "--shared-memory", "--device",
                     '{"driver":"vfio-user-pci","socket":{"type":"unix","path":"%s"}}' % (work / "gpu"),
                     "--expect", expect, "--timeout", str(args.timeout), "--log", args.output / "boot.log"])
                said = model.communicate(timeout=20)[0]
            finally:
                model.kill()
    print(said, end="")
    good = result.returncode == 0 and "8 colours" not in said and "picture: 1920x1080" in said and picture.exists() \
        and said.count(" stopped: ") == said.count(" was reset") and ("copy engine 0: 0 KiB," in said) == args.no_copy \
        and (not args.client or b"CLIENT PASS" in (args.output / "boot.log").read_bytes())
    print("AMD model:", "PASS" if good else "FAIL")
    return not good


if __name__ == "__main__":
    sys.exit(main())
