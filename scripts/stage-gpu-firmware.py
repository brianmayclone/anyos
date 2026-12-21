#!/usr/bin/env python3
"""Stage the tested local GPU firmware in a private anyOS sysroot overlay."""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile

FILES = {
    "amd": [
        ("amdgpu/psp_13_0_5_toc.bin", 1792,
         "2dfcc2b4d6b7f072a471da3852164560ae709bb563626997c41ef1ef17588bbe"),
        ("amdgpu/vcn_3_1_2.bin", 572368,
         "3d873655b03ebf722d37c831bb718ac325677eab4f2b1783b667d7823c043a8c"),
    ],
    "amd-compute": [
        ("amdgpu/psp_13_0_5_toc.bin", 1792,
         "2dfcc2b4d6b7f072a471da3852164560ae709bb563626997c41ef1ef17588bbe"),
        ("amdgpu/sdma_5_2_6.bin", 34048,
         "3a163db00eb7e4752be8adbd61cf7dd8f08d924e59a6f798ced7dfcd89f340ed"),
        ("amdgpu/gc_10_3_6_ce.bin", 263296,
         "670b41f58a4799997ffc1ecb7b8f8365bd3d995623b445b53bcdcda39fd446fd"),
        ("amdgpu/gc_10_3_6_pfp.bin", 263424,
         "3b67cbd55ed7cbd6a3ae2092793337a25b667202a50f8e74faee4b2a46e46fb2"),
        ("amdgpu/gc_10_3_6_me.bin", 263424,
         "6e39cdb6f6656525c5aad79b34083f73f21deb0fcce0417fa92e5e51c4df6b13"),
        ("amdgpu/gc_10_3_6_mec.bin", 268592,
         "350c480c7b6653b0b5c7b947798095aee81842fe4045df2d8c2d363cad4f441c"),
        ("amdgpu/gc_10_3_6_rlc.bin", 177104,
         "acfbac75c0dcfbfe40e222640ef17eb3dc8d206d30bc3863f275f2dd1cb132a5"),
    ],
    "nvidia": [
        ("nvidia/gb202/gsp/bootloader-570.144.bin", 200812,
         "d40b48e431d1707dc77af3605db358ed7a32ebfc2830eb74de2eddb4d3025071"),
        ("nvidia/gb202/gsp/fmc-570.144.bin", 199820,
         "cb59a35c1d4bd1274d7267fd10243c29f843ff41c851b9cbd59f5af2ddd7fece"),
        ("nvidia/gb202/gsp/gsp-570.144.bin", 63571696,
         "a8c3ebeed280323aedb51c061f321e73379cce7a9ae643a33dd03915df027f7f"),
    ],
}


def pascal_files():
    manifest = Path(__file__).resolve().parents[1] / "drivers/gpu/nvidia/gp108.manifest"
    files = []
    for line in manifest.read_text(encoding="ascii").splitlines():
        sha, size, name = line.split()
        if (len(Path(name).parts) != 2 or name.split("/")[0] not in ("acr", "gr", "sec2")
                or not name.endswith(".bin") or not 0 < int(size) <= 128 * 1024):
            raise ValueError(f"invalid GP108 firmware manifest entry {name}")
        files.append(("nvidia/gp108/" + name, int(size), sha))
    if len(files) != 19 or len({name for name, _, _ in files}) != 19:
        raise ValueError("incomplete GP108 firmware manifest")
    return files


def verified(source, size, sha):
    if source.is_file():
        with source.open("rb") as stream:
            data = stream.read(size + 1)
    else:
        packed = source.with_suffix(".bin.zst")
        # Read through stdin to handle firmware symlinks shared by GPU families.
        with packed.open("rb") as stream, subprocess.Popen(
            ["zstd", "-qd", "-c"], stdin=stream, stdout=subprocess.PIPE
        ) as process:
            data = process.stdout.read(size + 1)
            process.stdout.close()
            if process.wait():
                raise ValueError(f"decompression failed for {packed}")
    if len(data) != size or hashlib.sha256(data).hexdigest() != sha:
        raise ValueError(f"unexpected firmware version or damaged file {source}")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=Path("/lib/firmware"))
    parser.add_argument("--vendor", choices=[*FILES, "nvidia-gp108", "both"], default="both",
                        help="both stages both video drivers. AMD compute and Pascal GP108 firmware are opt-in.")
    parser.add_argument("--sysroot", type=Path, required=True, help="private mkimage overlay")
    args = parser.parse_args()
    vendors = ["amd", "nvidia"] if args.vendor == "both" else [args.vendor]
    if args.vendor == "nvidia-gp108":
        FILES["nvidia-gp108"] = pascal_files()
    root = args.sysroot.resolve()
    root.mkdir(exist_ok=True, parents=True)
    drivers = root / "System/Drivers"
    with tempfile.TemporaryDirectory(dir=root) as scratch:
        pending = []
        for vendor in vendors:
            for name, size, sha in FILES[vendor]:
                target = drivers / name
                if target.resolve() != target:
                    raise ValueError(f"unexpected output symlink {target}")
                if target.exists():
                    if target.stat().st_size != size or hashlib.sha256(target.read_bytes()).hexdigest() != sha:
                        raise ValueError(f"refusing to overwrite {target}")
                    print(f"verified {name}")
                    continue
                path = Path(scratch) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(verified(args.source / name, size, sha))
                pending.append((target, path))
        for target, path in pending:
            target.parent.mkdir(parents=True, exist_ok=True)
            with path.open("rb") as src, target.open("xb") as dest:
                shutil.copyfileobj(src, dest, length=1024 * 1024)
            print(f"staged {target.relative_to(root)}")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as exc:
        raise SystemExit(str(exc))
