#!/usr/bin/env python3
"""A volume goes back and forth between anyOS, Linux and an older anyOS.

anyOS leaves notes about renames in unused sectors. Neither the driver of Linux
nor fsck.exfat may object to them, and an old note must not undo what another
system did since. At the end the power fails during renames.

--linux is a kernel for virtual machines with virtio, --module its exfat.ko, and
--kernel the anyOS kernel under test. The older one comes from the base image.
"""
from collections import Counter
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel

MAGIC = b"anyOSren"
INIT = """#!/bin/busybox sh
/bin/busybox --install -s /bin
export PATH=/bin
mount -t devtmpfs d /dev; mount -t proc p /proc
insmod /exfat.ko
mount -t exfat /dev/vda /mnt && cd /mnt || echo LINUX-FAILED mount
set -e
trap 'echo LINUX-END $?; cd /; umount /mnt; poweroff -f' EXIT
. /steps
sync
find . -type f | sort | while read f; do echo "SUM $(md5sum < "$f" | cut -c1-32) $f"; done
dmesg | grep -i "exfat.*\\(error\\|corrupt\\|not properly\\)" && exit 9 || true
"""


def linux(args, work, volume, steps):
    root = work / "initrd"
    shutil.rmtree(root, ignore_errors=True)
    for name in ("bin", "dev", "proc", "mnt"):
        (root / name).mkdir(parents=True)
    shutil.copy(shutil.which("busybox"), root / "bin/busybox")
    shutil.copy(args.module, root / "exfat.ko")
    (root / "steps").write_text(steps + "\n")
    (root / "init").write_text(INIT)
    (root / "init").chmod(0o755)
    packed = work / "initrd.cpio"
    with packed.open("wb") as file:
        names = "\n".join(str(p.relative_to(root)) for p in root.rglob("*"))
        subprocess.run(["cpio", "-o", "-H", "newc", "--quiet"], input=names.encode(), stdout=file, cwd=root, check=True)
    out = subprocess.run(
        [args.qemu, "-enable-kvm", "-cpu", "host", "-m", "1024", "-nographic", "-no-reboot", "-kernel", args.linux,
         "-initrd", packed, "-append", "console=ttyS0 quiet panic=-1", "-drive", f"if=virtio,format=raw,file={volume}"],
        stdin=subprocess.DEVNULL, capture_output=True, timeout=300).stdout.decode(errors="replace")
    (args.output / "linux.log").open("a").write(out)
    assert "LINUX-END 0" in out and "LINUX-FAILED" not in out, out[-3000:]
    return {name: digest for digest, name in re.findall(r"SUM ([0-9a-f]{32}) \./([^\r\n]+)", out)}


def fsck(volume, when):
    result = subprocess.run(["fsck.exfat", "-n", volume], capture_output=True, text=True)
    text = result.stdout + result.stderr
    print(f"fsck {when}: {result.returncode} {text.strip().splitlines()[-1]}", flush=True)
    assert result.returncode == 0 and "clean" in text, text


def notes(volume):
    with volume.open("rb") as file:
        return file.read(8 << 20).count(MAGIC)


def main():
    cli = parser()
    cli.add_argument("--linux", required=True, type=Path)
    cli.add_argument("--module", required=True, type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    base = (ROOT / "current").resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        work = Path(work)
        volume = work / "volume.img"
        with volume.open("xb") as file:
            file.truncate(128 << 20)
        subprocess.run(["mkfs.exfat", "-q", "-L", "exchange", volume], check=True)
        old, new = work / "old.qcow2", work / "new.qcow2"
        flat = work / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        for disk in (old, new):
            overlay(base, disk, [])
        inject_esp_kernel(base / DISK, new, flat)

        def anyos(disk, moves):
            with boot(args, disk, fresh=True, cpus=2, scratch_partition=volume) as guest:
                for a, b in moves:
                    guest.command(f"mv /Volumes/disk1/{a} /Volumes/disk1/{b}")
                guest.command("umount /Volumes/disk1")

        def moved(files, moves):
            files = dict(files)
            for a, b in moves:
                files[b] = files.pop(a)
            return files

        def check(got, wanted, when):
            assert got == wanted, f"{when}: {set(got.items()) ^ set(wanted.items())}"
            print("PASS", when, flush=True)

        files = linux(args, work, volume, "mkdir ziel\nfor i in 0 1 2 3 4 5 6 7 8 9; do "
                      "dd if=/dev/urandom of=a-file-with-a-rather-long-name-$i bs=1k count=$((i*37+5)) 2>/dev/null; done")
        name = [f"a-file-with-a-rather-long-name-{i}" for i in range(10)]
        assert len(files) == 10 and len(set(files.values())) == 10

        moves = [(name[i], f"ziel/moved-{i}") for i in range(4)]
        anyos(new, moves)
        assert notes(volume) >= 2, "anyOS left no notes, so this test shows nothing"
        fsck(volume, "with notes of anyOS")
        # The last two renames, which the notes describe, go back. Clusters of
        # removed files get other owners.
        back = [("ziel/moved-3", name[3]), ("ziel/moved-2", name[2])]
        steps = "".join(f"mv {a} {b}\n" for a, b in back) + \
            "rm ziel/moved-1\nfor i in 1 2 3 4 5; do dd if=/dev/urandom of=ziel/linux-$i bs=1k count=60 2>/dev/null; done"
        files = moved(moved(files, moves), back)
        got = linux(args, work, volume, steps)
        del files["ziel/moved-1"]
        check({k: v for k, v in got.items() if "linux-" not in k}, files, "Linux reads and changes a volume with notes")
        files = got
        fsck(volume, "after Linux")

        # An older version knows nothing about the notes that are still there.
        moves = [(name[2], name[1]), (name[3], name[2]), (name[1], name[3])]
        anyos(old, moves)
        files = moved(files, moves)
        fsck(volume, "after an older anyOS")
        moves = [(name[4], "ziel/again"), ("ziel/again", name[4]), (name[5], "ziel/last")]
        anyos(new, moves)
        files = moved(files, moves)
        fsck(volume, "after anyOS again")
        check(linux(args, work, volume, "true"), files, "old notes undo nothing")

        # The power fails while the disk still has work to do.
        cut = 0
        for run in range(4):
            with boot(args, new, fresh=True, cpus=2, scratch_partition=volume) as guest:
                moves = [(a, f"cut-{run}-{i}") for i, a in enumerate(sorted(files))]
                guest.send("block_set_io_throttle extra 0 0 0 12 0 0")
                line = "; ".join(f"mv /Volumes/disk1/{a} /Volumes/disk1/{b}" for a, b in moves[:4])
                guest.enter(line)
                time.sleep(2 + run * 1.5)
                guest.process.kill()
                guest.process.wait()
            # Linux changes the volume before anyOS can repair it.
            seen = linux(args, work, volume, f"dd if=/dev/urandom of=between-{run} bs=1k count=90 2>/dev/null")
            twice = [digest for digest, count in Counter(seen.values()).items() if count > 1]
            cut += len(twice)
            anyos(new, [])
            fsck(volume, f"after loss of power {run}, {len(twice)} files had two names")
            got = linux(args, work, volume, "true")
            wanted = Counter(files.values()) + Counter([seen[f"between-{run}"]])
            assert Counter(got.values()) == wanted, f"run {run}: {sorted(got)} instead of {sorted(files)}"
            files = got
        print(f"PASS loss of power, Linux, repair ({cut} files had two names)")


if __name__ == "__main__":
    main()
