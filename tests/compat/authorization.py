"""Run native authorization and WXE checks in isolated, offline anyOS guests."""
import argparse
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import tempfile
import time

from linux_gui import boot
from qmp_mouse import pointer
from run import check

REPO = Path(__file__).resolve().parents[2]


def build_program(build, work, dest, source):
    """Build one file for anyOS itself."""
    # Keep Cargo state and the lockfile outside the project workspace.
    (work / "Cargo.toml").write_text(f"""
[workspace]
[package]
name = "{source.stem}"
version = "0.1.0"
edition = "2021"
[dependencies]
anyos_std = {{ path = "{REPO / 'libs/stdlib'}" }}
[[bin]]
name = "{source.stem}"
path = "{source.name}"
""")
    shutil.copyfile(source, work / source.name)
    subprocess.run([
        "cargo", "rustc", "--release", "--offline", "--quiet",
        "--manifest-path", work / "Cargo.toml", "--target-dir", work / "target",
        "--target", REPO / "x86_64-anyos-user.json", "-Zbuild-std=core,alloc",
        "-Zbuild-std-features=compiler-builtins-mem",
        "--", f"-Clink-arg=-T{REPO / 'libs/stdlib/link.ld'}",
    ], cwd=REPO, check=True)
    subprocess.run([build / "buildsystem/anyelf", "bin",
                    work / f"target/x86_64-anyos-user/release/{source.stem}.elf", dest], check=True)


def build_probe(build, work, dest):
    build_program(build, work, dest, Path(__file__).with_suffix(".rs"))


def check_user(guest, mouse):
    guest.open_terminal()
    guest.enter("authtest")
    guest.wait(b"APPROVAL_DENY_READY", 15)
    time.sleep(1)
    guest.screenshot("deny")
    guest.key("esc")
    guest.wait(b"APPROVAL_GRANT_READY", 10)
    time.sleep(1)
    mouse((918, 275), "left-down", "left-up")
    token = secrets.token_hex(8)
    guest.enter(token)
    time.sleep(1)
    guest.screenshot("wrong")
    check(token.encode() not in guest.log.read_bytes(), "test input found in serial output")
    mouse((653, 521), "left-down", "left-up")
    guest.wait(b"APPROVAL_SCOPED_OK", 10)
    guest.wait(b"APPROVAL_SETUP_READY", 10)
    time.sleep(1)
    guest.screenshot("setup")
    mouse((653, 521), "left-down", "left-up")
    guest.wait(b"APPROVAL_SETUP_OK", 10)
    guest.wait(b"APPROVAL_PLACE_READY", 10)
    time.sleep(1)
    guest.screenshot("place")
    mouse((653, 521), "left-down", "left-up")
    guest.wait(b"APPROVAL_PLACE_OK", 10)
    guest.wait(guest.done, 5)
    time.sleep(1)
    # The system start has set up WXE, so this asks nobody.
    guest.command("wxe setup", timeout=10)
    guest.screenshot("runtime")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=REPO / "build")
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    build = args.build.resolve()
    kernel = args.kernel or build / "kernel/x86_64-anyos/release/anyos_kernel.elf"
    logs = Path(tempfile.mkdtemp(prefix="authorization-", dir=build))
    print("Logs in", logs, flush=True)
    with tempfile.TemporaryDirectory(dir=logs) as tmp, tempfile.TemporaryDirectory() as sockets:
        work = Path(tmp)
        root = work / "root"
        disk = work / "guest.img"
        # Links are enough: only the new probe is written.
        shutil.copytree(build / "sysroot", root, symlinks=True, copy_function=os.link)
        build_probe(build, work, root / "System/bin/authtest")
        subprocess.run([
            build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
            "--kernel", kernel, "--output", disk, "--image-size", "4096", "--sysroot", root,
        ], check=True)
        args.output = logs / "administrator"
        args.output.mkdir()
        with boot(args, disk, fresh=True) as guest:
            check(b"APPROVAL_EXISTING_OK" in guest.command("authtest", timeout=10),
                  "existing administrator rights were not recognized")
        args.output = logs / "standard"
        args.output.mkdir()
        qmp = str(Path(sockets) / "qmp")
        with boot(args, disk, fresh=True, qmp=qmp, standard_user=True) as guest:
            time.sleep(4)
            with pointer(guest, qmp) as mouse:
                check_user(guest, mouse)
    print("PASS existing rights, cancellation, release, scoped writes and WXE setup")


if __name__ == "__main__":
    main()
