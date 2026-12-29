"""Observe SATA on a private overlay with a verbose boot.

--write --cut models loss of the guest after sync returns. The host page
cache survives. This does not model loss of power to a physical disk.
Adding --during starts a 4096-byte overwrite without truncating the file.
The scratch backend holds that request before writing or acknowledging it.
The test checks the old file offline and again through a new guest. No
partial writes or completion of the second fsync are assumed.
"""
from contextlib import nullcontext
import hashlib
import json
from pathlib import Path
import re
import signal
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import DISK, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check, guest_diagnostics


def verify(log, scratch=False):
    lines = [line for line in log.splitlines() if b"AHCI:" in line and b"link power" in line]
    ports = [b"0", b"1"] if scratch else [b"0"]
    check(len(lines) == len(ports), "expected one sample per attached SATA disk")
    controller_flags = set()
    for port in ports:
        prefix = b"AHCI: port " + port
        check(prefix + b" sig=0x00000101 det=3 (SATA disk)" in log, "wrong SATA port")
        samples = [line for line in lines if prefix + b" link power " in line]
        check(len(samples) == 1, f"missing or duplicate sample for port {port!r}")
        print(samples[0])
        sample = re.search(
            prefix + rb" link power salp=([01]) alpe=0 hipm=[01?] dipm=[01?] dipm_on=[0?] link=active$",
            samples[0],
        )
        check(sample is not None, f"unexpected SATA state for port {port!r}")
        controller_flags.add(sample.group(1))
    check(len(controller_flags) == 1, "inconsistent SALP on the same controller")
    check(b"[OK] AHCI initialized (port 0, DMA mode)" in log, "no AHCI DMA")
    check(not guest_diagnostics(log), "guest diagnostics")


def verify_disk(log):
    check(b"AHCI: additional disk on port 1" in log, "missing SATA disk")
    check(b"command failed after retries" not in log and b"AHCI flush failed" not in log,
          "disk operation failed")


def unmount(guest, marker):
    guest.command("umount /Volumes/disk1", expected_status=0)
    check(marker not in guest.command("mount"), "test volume still mounted")


def cold_read(args, base, scratch, pattern, marker):
    # A fresh system overlay has neither the injected source nor a previous copy.
    import guest_files
    cold = args.output / "cold.qcow2"
    overlay(base, cold, [(args.flat.resolve(), "/System/kernel.bin")])
    inject_esp_kernel(base / DISK, cold, args.flat)
    with boot(args, cold, fresh=True, cpus=2, scratch_partition=scratch) as guest:
        check(marker in guest.command("mount"), "missing volume after cold boot")
        guest.command("cp /Volumes/disk1/pattern.bin /cold.bin", expected_status=0)
        guest.command("sync", expected_status=0)
        unmount(guest, marker)
    log = guest.log.read_bytes()
    verify(log, scratch=True)
    verify_disk(log)
    actual = guest_files.read(cold, ["/cold.bin"])["/cold.bin"]
    check(actual == pattern, "cold guest readback mismatch")
    print("PASS SATA cold guest readback", len(actual), hashlib.sha256(actual).hexdigest())


def main():
    cli = parser()
    cli.add_argument("--flat", required=True, type=Path)
    cli.add_argument("--write", action="store_true", help="copy an unaligned file to a disposable second disk")
    cli.add_argument("--cut", action="store_true", help="kill the VM after sync, leaving the test disk mounted")
    cli.add_argument("--during", action="store_true", help="hold an overwrite after sync before killing QEMU")
    args = cli.parse_args()
    if args.during and not args.cut:
        cli.error("--during requires --cut")
    if args.cut and not args.write:
        cli.error("--cut requires --write")
    if args.nvme:
        cli.error("requires SATA boot")
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    disk = args.output / "vm.qcow2"
    files = [(args.flat.resolve(), "/System/kernel.bin")]
    scratch = None
    backend = nullcontext()
    if args.write:
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "graphics"))
        from xhci_storage import payload, volume
        scratch = args.output / "sata.img"
        volume(scratch, False)
        source = args.output / "pattern.bin"
        pattern = hashlib.shake_256(b"AHCI port 1").digest(1024 * 1024 + 513)
        source.write_bytes(pattern)
        files.append((source, "/pattern.bin"))
        if args.during:
            from ahci_pending import hold_write
            replacement = hashlib.shake_256(b"SATA replacement").digest(4096)
            new = args.output / "new.bin"
            new.write_bytes(replacement)
            files.append((new, "/new.bin"))
            backend = hold_write(args, scratch, replacement, pattern)
    overlay(base, disk, files)
    inject_esp_kernel(base / DISK, disk, args.flat)
    with backend as held, boot(args, disk, fresh=True, cpus=2, scratch_partition=scratch) as guest:
        guest.command("/system/bin/uname -a", expected_status=0)
        if args.write:
            marker = b"/Volumes/disk1 type exfat"
            check(marker in guest.command("mount"), "missing test volume")
            guest.command("cp /pattern.bin /Volumes/disk1/pattern.bin", expected_status=0)
            guest.command("sync", expected_status=0)
            if args.cut:
                if args.during:
                    guest.enter("dd if=/new.bin of=/Volumes/disk1/pattern.bin bs=4096 count=1 conv=notrunc,fsync")
                    check(held.wait(20), "overwrite never reached backing disk")
                guest.process.kill()
                check(guest.process.wait(timeout=10) == -signal.SIGKILL, "guest did not stop abruptly")
                print("PASS VM killed after sync without unmount")
            else:
                unmount(guest, marker)
    log = guest.log.read_bytes()
    verify(log, scratch=args.write)
    if args.write:
        verify_disk(log)
        actual = payload(scratch)
        check(actual == pattern, "offline SATA content mismatch")
        subprocess.run(["fsck.exfat", "-n", scratch], check=True)
        print("PASS offline SATA readback", len(actual), hashlib.sha256(actual).hexdigest())
        if args.cut:
            guest.log.rename(args.output / "before-cut.log")
            cold_read(args, base, scratch, pattern, marker)
    print("PASS SATA boot and passive link sample")


if __name__ == "__main__":
    main()
