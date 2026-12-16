#!/usr/bin/env python3
"""Exercise original Q8_0 Qwen models on a private anyOS disk. No model is downloaded."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests"))
from compat.desktop import desktop
from compat.run import check

SMALL = "ca59ca7f13d0e15a8cfa77bd17e65d24f6844b554a7b6c12e07a5f89ff76844e"
CODER = "507de59046601282ba768a9789900e6ccf60ed93ddf346730b7c68eb0715bc47"
DRAFT = "/Users/root/Driver-1b36-0005-00ff00-00.txt"


def make_image(model, work):
    build = ROOT / "build"
    root = work / "root"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    # Copy to the disposable tree only. Verify the exact bytes mkimage will read.
    path = root / "q.gguf"
    with model.open("rb") as src, path.open("xb") as dst:
        shutil.copyfileobj(src, dst, 1 << 20)
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
    check(digest.hexdigest() in (SMALL, CODER), "unexpected GGUF digest")
    disk = work / "test.img"
    with (work / "mkimage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        build / "bootx64.efi", "--kernel",
                        build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", "4096", "--sysroot", root],
                       stdout=log, check=True)
    return disk, digest.hexdigest() == CODER


def enter(guest, command):
    keys = {" ": "spc", ".": "dot", "y": "z", "z": "y", "-": "slash", "/": "shift-7",
            ":": "shift-dot"}
    for c in command:
        guest.key("shift-" + c.lower() if c.isupper() else keys.get(c, c))
    guest.key("ret")


def draft(args):
    with desktop(args, extra_devices=("pci-testdev",), memory_mib=8192) as (guest, _):
        check(b"PCI 1b36:0005" in guest.command("ai devices"), "expected QEMU test device")
        enter(guest, "ai draft-native /q.gguf 1b36:0005")
        out = guest.wait(rb"lxe exit: tid=\d+ parent=\d+ code=\d+ ", 240)
        check(b"unverified text draft saved to " + DRAFT.encode() in out
              and out.endswith(b"code=0 "), "model produced no accepted proposal")
        time.sleep(.8)
        enter(guest, "cat " + DRAFT)
        out = guest.wait(guest.done, 30)
        time.sleep(.8)
        guest.screenshot("draft")
        return out


def build_reviewed(output, log):
    """The compiler sees only one of two pre-reviewed equivalent predicates."""
    lines = log.replace(b"\r", b"").splitlines()
    marker = lines.index(b"Rust identity check")
    source = b"\n".join(lines[marker + 1:marker + 4])
    header = b"fn matches_device(vendor_id: u16, device_id: u16) -> bool {\n    "
    allowed = [header + expr + b"\n}" for expr in (
        b"(vendor_id == 0x1b36) && (device_id == 0x0005)",
        b"vendor_id == 0x1b36 && device_id == 0x0005",
    )]
    check(source in allowed and b"match=1b36:0005" in lines, "unexpected Rust predicate")
    output.mkdir(parents=True, exist_ok=True)
    # Work from a copy of the reviewed driver. Do not mount or load the result.
    with tempfile.TemporaryDirectory() as folder:
        tmp = Path(folder)
        example = Path("examples/drivers/pci_identity")
        for part in (example, Path("buildsystem/anyelf/src")):
            shutil.copytree(ROOT / part, tmp / part, ignore=shutil.ignore_patterns("target"))
        for part in ("kernel/src/drivers/kdrv/abi.rs", "x86_64-anyos.json"):
            (tmp / part).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / part, tmp / part)
        main = tmp / example / "src/main.rs"
        text = main.read_text()
        condition = "dev.vendor_id != 0x1b36\n        || dev.device_id != 5"
        check(text.count(condition) == 1, "review the changed reference driver before testing")
        text = text.replace(condition, "!matches_device(dev.vendor_id, dev.device_id)")
        main.write_text(text + "\n" + source.decode("ascii") + "\n")
        shutil.copyfile(main, output / "reviewed.rs")
        subprocess.run(["bash", tmp / example / "build.sh", output.resolve()], check=True)
    check((output / "Identity.ddv/driver.kdrv").stat().st_size > 0, "missing driver")
    print("PASS compiled the checked PCI expression inside the reviewed fixture, no module loaded")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--host-gpu", help="explicitly test the selected shared DRM render node")
    parser.add_argument("--draft", action="store_true", help="Coder only, test a PCI identity proposal")
    args = parser.parse_args()
    args.output = Path(tempfile.mkdtemp(prefix="qwen-", dir=ROOT / "build"))
    print(args.output, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as folder:
        args.image, coder = make_image(args.model, Path(folder))
        if args.draft:
            check(coder, "the draft test requires Qwen2.5-Coder-1.5B")
            build_reviewed(args.output / "review", draft(args))
        if args.host_gpu:
            subprocess.run([sys.executable, "-u", ROOT / "tests/graphics/shared_gpu.py",
                            "--host-gpu", args.host_gpu, "--image", args.image, "--qemu", args.qemu,
                            "--ovmf", args.ovmf, "--qwen-coder" if coder else "--qwen", "/q.gguf"],
                           check=True)
        elif not args.draft:
            with desktop(args, memory_mib=8192 if coder else 4096) as (guest, _):
                out = guest.command("ai infer --cpu /q.gguf 8 what is the capital of france answer with one word", 180)
                check(b"ai: output=Paris" in out and b"ai: generated=1 " in out, "CPU reference")
            print("PASS CPU reference")


if __name__ == "__main__":
    main()
