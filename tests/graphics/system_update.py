#!/usr/bin/env python3
"""Exercise the shipped updater on a private disk with an ephemeral public key."""

import argparse
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def run(*cmd):
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)


def setup(args, tmp):
    disk = tmp / "test.img"
    subprocess.run(["cp", "--sparse=always", args.image, disk], check=True)
    args.image = disk
    root = tmp / "root"
    tools = root / "System/bin"
    tools.mkdir(parents=True)
    exe = Path("build/sysroot/System/bin/sysupdate").read_bytes()
    keys = []
    for name in ("release", "release-next"):
        key = tmp / (name + ".pem")
        run("openssl", "genpkey", "-algorithm", "RSA", "-pkeyopt",
            "rsa_keygen_bits:3072", "-out", key)
        keys.append(key)
        modulus = bytes.fromhex(
            subprocess.check_output(["openssl", "rsa", "-in", key, "-modulus", "-noout"])
            .decode().split("=")[1]
        )
        trusted = Path("bin/sysupdate/src", name + ".modulus").read_bytes()
        assert len(trusted) == len(modulus) == 384 and exe.count(trusted) == 1
        exe = exe.replace(trusted, modulus)
    (tools / "sysupdate").write_bytes(exe)
    (tools / "first").write_text("old")
    release = tmp / "release/System/bin"
    release.mkdir(parents=True)
    (release / "first").write_text("new")
    (release / "second").write_text("additional data")
    kernel = tmp / "krnl64"
    run(
        "xorriso",
        "-osirrox",
        "on",
        "-indev",
        "build/anyos.iso",
        "-extract",
        "/SYSTEM/KRNL64",
        kernel,
    )
    kernel.chmod(0o600)
    with kernel.open("ab") as out:
        out.write(bytes(512))
    tag = "1.0.99999"
    run(
        sys.executable,
        "scripts/pack_update.py",
        "--incomplete",
        tmp / "release",
        kernel,
        root / "pkg",
        tag,
    )
    shutil.copytree(root / "pkg", root / "oldkey")
    for folder, key in zip(("oldkey", "pkg"), keys):
        run("openssl", "dgst", "-sha256", "-sign", key, "-out",
            root / folder / "anyos-x86_64.sig", root / folder / "anyos-x86_64.manifest")
    shutil.copytree(root / "pkg", root / "bad")
    (root / "bad/anyos-x86_64.sig").write_bytes(bytes(len(modulus)))
    shutil.copytree(root / "pkg", root / "broken")
    with (root / "broken/anyos-x86_64.payload").open("r+b") as out:
        out.seek(4)
        out.write(b"X")
    run(
        "build/buildsystem/mkimage",
        "--uefi",
        "--bootloader",
        "build/bootx64.efi",
        "--kernel",
        "build/kernel/x86_64-anyos/release/anyos_kernel.elf",
        "--output",
        disk,
        "--image-size",
        "4096",
        "--sysroot",
        root,
    )
    return tag


def test(args, tag):
    out = args.output
    for boot in range(2):
        args.output = out / str(boot)
        with desktop(args, snapshot=False, reboot=bool(boot)) as (guest, mouse):

            def command(s, expected):
                print(s, flush=True)
                guest.enter("sysupdate " + s)
                print(guest.wait(expected, 45)[-100:], flush=True)
                time.sleep(0.6)

            if not boot:
                command("check-local /oldkey", rb"UPDATE PLAN 1.0.99999 3 ")
                command("check-local /bad", rb"UPDATE ERROR signature")
                command("check-local /pkg", rb"UPDATE PLAN 1.0.99999 3 ")
                command("install-local /broken " + tag, rb"UPDATE ERROR signature")
                command("check-local /pkg", rb"UPDATE PLAN 1.0.99999 3 ")
                command("install-local /pkg " + tag, rb"UPDATE DONE 1.0.99999")
            command("check-local /pkg", rb"UPDATE PLAN 1.0.99999 0 ")
            guest.screenshot("verified")
            guest.send("stop")
    print(
        "PASS signed update, rejected signature and payload, cold boot and file hashes"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/updates/test")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        test(args, setup(args, Path(work)))
