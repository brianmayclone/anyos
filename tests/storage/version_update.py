"""File versions over starts: switched off and on again, and a system update (#3203).

  version_update.py --base BASE --kernel FLAT --sysroot BUILT --output DIR

The choice made with settingsctl stays after a start. The update comes from a
disposable key, on a disk where old versions have to give way for it. Then the
new system starts, and the files and the remaining versions are whole.
"""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "scripts")]
from pack_update import package  # noqa: E402

TAG = "1.0.99999"
SIZE = 700 << 20


def build_update(args):
    """(updater that trusts a disposable key, folder with the signed update)"""
    out, tree = args.output, args.output / "release"
    (tree / "System/share").mkdir(parents=True)
    with (tree / "System/share/probe3203.bin").open("wb") as probe:
        for number in range(SIZE >> 20):
            probe.write(number.to_bytes(4, "little") * (1 << 18))
    # Another kernel than the one that runs, or the update would skip it
    kernel = out / "krnl64"
    kernel.write_bytes(args.kernel.read_bytes() + bytes(512))
    package(tree, kernel, out / "pkg", TAG)
    with tempfile.TemporaryDirectory() as work:
        key = Path(work) / "test.pem"
        subprocess.run(["openssl", "genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:3072", "-out", key],
                       check=True, stderr=subprocess.PIPE)
        modulus = bytes.fromhex(subprocess.check_output(
            ["openssl", "rsa", "-in", key, "-modulus", "-noout"]).decode().split("=")[1])
        trusted = (ROOT / "bin/sysupdate/src/release.modulus").read_bytes()
        exe = (args.sysroot / "System/bin/sysupdate").read_bytes()
        assert len(trusted) == len(modulus) == 384 and exe.count(trusted) == 1
        (out / "updater").write_bytes(exe.replace(trusted, modulus))
        subprocess.run(["openssl", "dgst", "-sha256", "-sign", key, "-out", out / "pkg/anyos-x86_64.sig",
                        out / "pkg/anyos-x86_64.manifest"], check=True)
    return out / "updater", out / "pkg"


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for option in ("base", "kernel", "sysroot", "output"):
        cli.add_argument("--" + option, type=Path, required=True)
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    args = cli.parse_args()
    from common_base import overlay
    from guest_probe import build_probe
    from linux_gui import boot
    from overlay_files import inject_esp_kernel
    base, args.kernel, args.sysroot = (p.resolve(strict=True) for p in (args.base, args.kernel, args.sysroot))
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    updater, update = build_update(args)
    probe = build_probe(args.output, base / "buildsystem/anyelf", Path(__file__).with_name("version_guest.rs"), "versionguest")
    files = [(probe, "/System/bin/versionguest"), (args.kernel, "/System/kernel.bin"), (updater, "/System/bin/sysupdate"),
             (update, "/pkg")]
    # The init of today needs the libraries of today.
    files += [(args.sysroot / name, "/" + name) for name in
              ("System/init", "System/bin/settingsctl", "Libraries/libanyui.so", "Libraries/libfont.so")]
    disk = args.output / "guest.qcow2"
    overlay(base, disk, files)
    inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel)
    log = args.output / "verify.log"

    def start(number, steps):
        with boot(args, disk, fresh=number == 1, online=False) as guest:
            for command, expected in steps:
                reply = guest.command(command, timeout=900, expected_status=0)
                if expected not in reply:
                    raise SystemExit(f"start {number}, {command}: no {expected.decode()} in {reply[-400:]}")
                print(f"PASS start {number}: {command}", flush=True)
            guest.command("sync", timeout=120, expected_status=0)
        text = log.read_bytes()
        log.rename(args.output / f"start-{number}.log")
        if b"init completed (exit=0)" not in text:
            raise SystemExit(f"init failed in start {number}")
    try:
        start(1, [("versionguest state", b"STATE 1 of 1"), ("settingsctl file-versions off", b""),
                  # What exists stays readable, and nothing is added.
                  ("versionguest state", b"STATE 0 of 1")])
        start(2, [("versionguest state", b"STATE 0 of 1"), ("settingsctl file-versions on", b""),
                  ("versionguest state", b"STATE 1 of 2"), ("versionguest before-update", b"BEFORE_OK"),
                  ("sysupdate install-local /pkg " + TAG, b"UPDATE DONE " + TAG.encode())])
        start(3, [("versionguest after-update", b"AFTER_OK"), ("sysupdate check-local /pkg", b"UPDATE PLAN " + TAG.encode() + b" 0 "),
                  ("versionguest state", b"STATE 1 of")])
    finally:
        disk.unlink(missing_ok=True)
    print("File versions over starts and an update passed")


if __name__ == "__main__":
    main()
