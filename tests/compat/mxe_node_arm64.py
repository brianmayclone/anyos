#!/usr/bin/env python3
"""Exercise a user-supplied Darwin ARM64 Node binary on a temporary MXE disk."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from mxe_native_arm64 import image


def stage(work, args):
    root = work / "add"
    root.mkdir()
    shutil.copyfile(args.node, root / "node")
    shutil.copyfile(Path(__file__).with_suffix(".cjs"), root / "n.cjs")
    if args.host:
        folder = root / "System/mxe/bin"
        folder.mkdir(parents=True)
        shutil.copyfile(args.host, folder / "mxe-host")
    disk = work / "test.img"
    shutil.copyfile(args.image, disk)
    size, remain = divmod(disk.stat().st_size, 1024**2)
    if remain:
        raise ValueError("Expected a raw anyOS disk with a whole number of MiB")
    subprocess.run([args.mkimage.resolve(), "--arm64", "--image-size", str(size),
                    "--sysroot", "add", "--output", disk.name], cwd=work, check=True,
                   stdout=subprocess.DEVNULL)


def exercise(guest):
    image.sign_in(guest)
    out = guest.command("mxe run /node --version", 120)
    version = re.search(rb"(?m)^v[0-9]+\.[0-9]+\.[0-9]+\r?$", out)
    if not version or b"spawn: '/System/mxe/bin/mxe-host'" not in out:
        raise RuntimeError("missing native MXE host or Node version")
    print("PASS Node", version[0].decode().strip(), flush=True)
    for name in ("files", "worker", "child", "http"):
        child = " /System/mxe/tests/case0.macho" if name == "child" else ""
        out = guest.command(f"mxe run /node /n.cjs {name}{child}", 120)
        if f"PASS {name}".encode() not in out:
            raise RuntimeError(f"missing result for {name}")
        print(f"PASS {name}", flush=True)


def main():
    build = Path("build/arm64")
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--kernel", type=Path, default=build / "kernel.elf")
    cli.add_argument("--image", type=Path, default=build / "anyos-mxe.img")
    cli.add_argument("--mkimage", type=Path, default=build / "tools/mkimage")
    cli.add_argument("--node", type=Path, required=True)
    cli.add_argument("--host", type=Path, help="override mxe-host on the temporary image")
    cli.add_argument("--log", type=Path, help="retain the guest serial log")
    args = cli.parse_args()
    with tempfile.TemporaryDirectory(prefix="native-node-") as tmp:
        work = Path(tmp)
        stage(work, args)
        try:
            image.check(work, args.kernel, exercise, cpu="max", memory="3G")
        finally:
            if args.log and (work / "serial").exists():
                shutil.copyfile(work / "serial", args.log)


if __name__ == "__main__":
    main()
