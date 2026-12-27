#!/usr/bin/env python3
"""Insert, change and pull out memory cards while anyOS runs.

usage: card_change.py DISK OUTPUT

QEMU changes only a card that is there at the start, so an empty one is pulled out
first. The second card comes after the first one was pulled out, also while a program writes on it. The host then compares the files.
"""
import re
import subprocess
import sys
import time
import types
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
import linux_gui
from fat_files import files
from run import check

MOUNTED = re.compile(rb"vfs: (/Volumes/\S+) .*has Fat")


def card(path, size, bits):
    path.unlink(missing_ok=True)
    with path.open("wb") as f:
        f.truncate(size << 20)
    subprocess.run(["/usr/sbin/mkfs.fat", "-F", str(bits), "-n", path.stem.upper(), path], check=True,
                   stdout=subprocess.DEVNULL)
    return path


def main():
    disk, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    cards = [card(out / "first.img", 512, 32), card(out / "second.img", 128, 16)]
    extra = ["-device", "sdhci-pci", "-drive", f"if=none,id=tcard,file={card(out / 'start.img', 64, 16)},format=raw", "-device", "sd-card,drive=tcard"]
    args = types.SimpleNamespace(output=out, qemu="/usr/bin/qemu-system-x86_64", ovmf="/usr/share/qemu/OVMF.fd",
                                 host_gpu=None, adjust_qemu=lambda command: command + extra)
    with linux_gui.boot(args, disk, fresh=True) as guest:
        def wait(pattern, start, what):
            for _ in range(100):
                found = re.search(pattern, guest.log.read_bytes()[start:])
                if found:
                    return found
                time.sleep(.1)
            check(False, what)

        def insert(image):
            start = guest.log.stat().st_size
            answer = guest.send(f"change tcard {image} raw")
            check("rror" not in str(answer), f"QEMU: {answer}")
            return wait(MOUNTED, start, f"{image.name} was not mounted").group(1).decode()

        def pull():
            guest.send("eject -f tcard")
            time.sleep(1.5)

        pull()
        for number, image in enumerate(cards):
            path = insert(image)
            guest.command(f"mkdir '{path}/folder'")
            guest.command(f"cp /System/bin/ls '{path}/folder/card {number}'")
            guest.command("sync")
            pull()
        for image, number in zip(cards, range(2)):
            have = files(image)
            check(set(have) == {f"folder/card {number}"}, f"{image.name}: {sorted(have)}")
        check(len({have for image in cards for have in files(image).values()}) == 1, "the copies differ")
        print("PASS two cards, one after the other", flush=True)

        path = insert(cards[0])
        guest.enter(f"dd if=/dev/zero of={path}/cut.bin bs=65536 count=4000")
        time.sleep(1)
        pull()
        guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), 60)
        path = insert(cards[1])
        guest.command(f"cp /System/bin/cat '{path}/after'")
        guest.command("sync")
        check("after" in files(cards[1]), "nothing can be written after a card was pulled out")
        check(b"PANIC" not in guest.log.read_bytes() and b"panicked" not in guest.log.read_bytes(), "the kernel stopped")
    for image in cards + [out / "start.img"]:
        image.unlink()
    print("PASS a card pulled out while a program writes")


if __name__ == "__main__":
    main()
