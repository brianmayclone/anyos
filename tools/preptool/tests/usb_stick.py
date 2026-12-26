"""Write a virtual USB stick on Linux, with everything that can go wrong.

    sudo python3 tests/usb_stick.py <program>

The kernel plays both sides: a mass storage gadget on a virtual controller,
connected to the same computer through usbip. The program sees a removable USB
drive like any other. Meant for a disposable computer. Refuses to run where a
removable drive is already connected.
"""
import os
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

MB = 1 << 20
SIZE = 512 * MB
G = Path("/sys/kernel/config/usb_gadget/stick")


def run(*words, ok=True):
    done = subprocess.run(words, capture_output=True, text=True)
    if ok and done.returncode:
        sys.exit(f"{words}: {done.stdout}{done.stderr}")
    return done.stdout


def until(what, value, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if got := value():
            return got
        time.sleep(.2)
    sys.exit(f"no {what}\n" + run("dmesg", ok=False)[-3000:])


def drives(program):
    found = re.findall(r'Drive \{ id: "(.*?)", name: "(.*?)", bytes: (\d+) \}', run(program, "drives"))
    return [(a, b, int(c)) for a, b, c in found]


def gadget(back):
    run("modprobe", "-a", "usbip-vudc", "vhci-hcd", "usb_f_mass_storage", "libcomposite")
    for folder in ("strings/0x409", "configs/c.1/strings/0x409", "functions/mass_storage.0"):
        (G / folder).mkdir(parents=True)
    for name, text in {
        "idVendor": "0x1d6b", "idProduct": "0x0104", "strings/0x409/serialnumber": "1",
        "strings/0x409/manufacturer": "anyOS", "strings/0x409/product": "Test stick",
        "functions/mass_storage.0/lun.0/removable": "1", "functions/mass_storage.0/lun.0/file": str(back),
        "functions/mass_storage.0/lun.0/inquiry_string": "anyOS   Test stick      0001",
    }.items():
        (G / name).write_text(text)
    (G / "configs/c.1/mass_storage.0").symlink_to(G / "functions/mass_storage.0")
    (G / "UDC").write_text(os.listdir("/sys/class/udc")[0])
    subprocess.Popen(["usbipd", "--device"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)


def plug(program):
    run("usbip", "attach", "-r", "127.0.0.1", "-b", os.listdir("/sys/class/udc")[0])
    return until("stick", lambda: drives(program))[0]


def pull():
    run("usbip", "detach", "-p", "0")


def write(program, drive, image, at=None):
    """Lines of the writing part. `at` = (first line that matches, action)."""
    with socket.create_server(("127.0.0.1", 0)) as door:
        args = ["--write-stick", drive[0], str(drive[2]), drive[1], str(image), str(door.getsockname()[1]), "secret"]
        child = subprocess.Popen([program, *args])
        lines = []
        with door.accept()[0].makefile() as line:
            for text in map(str.strip, line):
                lines.append(text)
                if at and re.match(at[0], text):
                    threading.Thread(target=at[1]).start()
                    at = None
        child.wait(60)
    print("  ", lines[1:2], "...", lines[-1], flush=True)
    assert lines[0] == "secret" and not at, lines[-3:]
    return lines[-1]


def main():
    program = os.path.abspath(sys.argv[1])
    if drives(program):
        sys.exit("a removable drive is connected, nothing was done")
    work = Path(tempfile.mkdtemp())
    back, image, large, place = work / "back", work / "image", work / "large", work / "at"
    place.mkdir()
    with open(back, "wb") as f:
        f.truncate(SIZE)
    run("mkfs.vfat", str(back))
    image.write_bytes(os.urandom(MB) * 200 + b"end" * 1000)
    with open(large, "wb") as f:
        f.truncate(SIZE + MB)
    gadget(back)
    data = image.read_bytes()
    try:
        drive = plug(program)
        print("offered:", drive, flush=True)
        assert drive[1:] == ("anyOS Test stick", SIZE)
        node = "/dev/" + drive[0]

        print("in use")
        run("mount", node, str(place))
        with open(place / "open", "w"):
            assert write(program, drive, image) == "E busy"
        print("too small")
        assert write(program, drive, large) == "E size"
        assert run("findmnt", "-n", str(place)), "touched although too small"

        print("mounted, but not in use")
        assert write(program, drive, image) == "OK"
        assert not run("findmnt", "-n", str(place), ok=False)
        run("sync")
        assert back.read_bytes()[:len(data)] == data

        print("returns something else")
        def change():
            with open(back, "r+b") as f:
                f.seek(len(data) - 5000)
                f.write(b"wrong")
        assert write(program, drive, image, ("C ", change)) == "E damaged"

        print("pulled out while writing")
        assert write(program, drive, image, (r"W [2-9]\d{7}$", pull)) == "E drive"
        assert not any(back.read_bytes()[:4 * MB]), "an incomplete stick must not start"
        until("empty list", lambda: not drives(program))
        print("not there")
        assert write(program, drive, image) == "E drive"

        print("back again")
        drive = plug(program)
        assert write(program, drive, image) == "OK"
        print("pulled out while comparing")
        assert write(program, drive, image, ("C ", pull)) == "E drive"
    finally:
        pull_all = [p for p in Path("/sys/devices/platform/vhci_hcd.0").glob("usb*/*-1")]
        if pull_all:
            run("usbip", "detach", "-p", "0", ok=False)
        (G / "UDC").write_text("\n")
    print("PASS")


if __name__ == "__main__":
    main()
