"""Install a signed optional driver on a temporary shared-base overlay."""
from hashlib import sha256
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "scripts")]
from common_base import overlay
from guest_probe import build_probe
from linux_gui import boot, parser
from pack_drivers import pack


def test_sign(updater, out, folders):
    """Use a disposable key and private updater copy only for guest fixtures."""
    name = "anyos-x86_64.drivers"
    with tempfile.TemporaryDirectory() as work:
        key = Path(work) / "test.pem"
        subprocess.run(["openssl", "genpkey", "-algorithm", "RSA", "-pkeyopt",
                        "rsa_keygen_bits:3072", "-out", key], check=True, stderr=subprocess.PIPE)
        modulus = bytes.fromhex(subprocess.check_output(
            ["openssl", "rsa", "-in", key, "-modulus", "-noout"]).decode().split("=")[1])
        trusted = (ROOT / "bin/sysupdate/src/release.modulus").read_bytes()
        exe = updater.read_bytes()
        assert len(trusted) == len(modulus) == 384 and exe.count(trusted) == 1
        (out / "updater").write_bytes(exe.replace(trusted, modulus))
        for folder in folders:
            subprocess.run(["openssl", "dgst", "-sha256", "-sign", key, "-out",
                            folder / (name + ".sig"), folder / name], check=True)


def main():
    cli = parser()
    cli.add_argument("--version", required=True)
    cli.add_argument("--updater", type=Path, default=ROOT / "build/sysroot/System/bin/sysupdate")
    args = cli.parse_args()
    base = (ROOT / "build/common-base/current").resolve(strict=True)
    print("Baseline", base.name)
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    disk = out / "driver.qcow2"
    tool = build_probe(out, base / "buildsystem/anyelf", Path(__file__).with_name("manager.rs"), "drivercheck",
                       ["libdevices"])
    subprocess.run(["bash", ROOT / "examples/drivers/pci_identity/build.sh", out / "sample"], check=True)
    sample = out / "sample/Identity.ddv"
    pkg = out / "pkg"
    pack(args.version, pkg, [sample])
    index = pkg / "anyos-x86_64.drivers"
    pin = index.read_text().splitlines()[2].split()[1]
    other = out / "other"
    pack(args.version, other, [])
    payload = pkg / f"anyos-x86_64.{pin}.ddv"
    truncated = out / "partial"
    truncated.write_bytes(payload.read_bytes()[:-1])
    # Sign inconsistent fixtures independently of the packaging tool. A valid
    # catalog signature alone must not authorize an incompatible driver image.
    incompatible = out / "incompatible"
    mismatch = out / "mismatch"
    header = len((sample / "Info.conf").read_bytes())
    wrong_abi = bytearray(payload.read_bytes())
    wrong_abi[header + 8:header + 12] = (3).to_bytes(4, "little")
    wrong_id = payload.read_bytes().replace(b"match=1b36:0005", b"match=1b36:0006", 1)
    assert wrong_id != payload.read_bytes()
    abi_pin = sha256(wrong_abi).hexdigest()
    id_pin = sha256(wrong_id).hexdigest()
    for folder, data, digest in [(incompatible, wrong_abi, abi_pin), (mismatch, wrong_id, id_pin)]:
        folder.mkdir()
        (folder / f"anyos-x86_64.{digest}.ddv").write_bytes(data)
        (folder / index.name).write_text(index.read_text().replace(pin, digest))
    test_sign(args.updater, out, (pkg, other, incompatible, mismatch))
    bad = out / "bad"
    bad.write_bytes(bytes(384))
    damaged = out / "damaged"
    damaged.write_bytes(b"X" + payload.read_bytes()[1:])
    files = [(out / "updater", "/System/bin/sysupdate"), (tool, "/System/bin/drivercheck")]
    for folder, changed, replacement in [("pkg", None, None), ("bad", index.name + ".sig", bad),
                                          ("partial", payload.name, truncated),
                                          ("damaged", payload.name, damaged)]:
        files += [(replacement if f.name == changed else f, f"/{folder}/{f.name}") for f in pkg.iterdir()]
    for folder in (other, incompatible, mismatch):
        files += [(f, f"/{folder.name}/{f.name}") for f in folder.iterdir()]
    overlay(base, disk, files)
    args.persistent_overlay = True
    args.qemu = out / "qemu"
    args.qemu.write_text('#!/bin/sh\nexec qemu-system-x86_64 "$@" -device pci-testdev,addr=10 -device pci-testdev,addr=11\n')
    args.qemu.chmod(0o700)
    with boot(args, disk, fresh=True, online=False) as guest:
        for query, status, reply in [
            ("check-local /pkg 1b360006", 1, "ERROR device"),
            ("check-local /other 1b360005", 0, "DRIVER NONE"),
            ("check-local /bad 1b360005", 1, "ERROR signature"),
            ("check-local /pkg 1b360005", 0, "DRIVER AVAILABLE " + pin),
            ("install-local /pkg 1b360005 " + "0" * 64, 1, "ERROR changed"),
            ("install-local /incompatible 1b360005 " + abi_pin, 1, "ERROR driver"),
            ("install-local /mismatch 1b360005 " + id_pin, 1, "ERROR driver"),
            ("install-local /partial 1b360005 " + pin, 1, "ERROR signature"),
            ("install-local /damaged 1b360005 " + pin, 1, "ERROR signature"),
            ("install-local /pkg 1b360005 " + pin, 0, "DRIVER INSTALLED"),
            ("check-local /pkg 1b360005", 1, "ERROR installed"),
        ]:
            result = guest.command("sysupdate driver-" + query, timeout=60, expected_status=status)
            assert reply.encode() in result, result[-600:]
            print("PASS", reply, flush=True)
    (out / "verify.log").rename(out / "install-boot.log")
    for phase in ("remove", "verify"):
        with boot(args, disk, fresh=True, online=False) as guest:
            assert b"MANAGED_DRIVER_OK" in guest.command("drivercheck " + phase, timeout=60)
        (out / "verify.log").rename(out / (phase + "-boot.log"))
        print("PASS", phase)


if __name__ == "__main__":
    main()
