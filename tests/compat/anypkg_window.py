#!/usr/bin/env python3
"""Install a signed package by double-clicking it, and packages of apkg.

English, 1024x768, ordinary user. --user is the folder with the programs built
for anyOS (after `anyelf bin`) with libanyui.so and anypkg.ico of the same
build, --make the tool anypkg-make. The keys exist only for this run.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "PrepTool/packages")
from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from run import check

SOURCE = Path(__file__).resolve().parents[2]
# The window is 480x360 and centred by the desktop.
PRIMARY = (690, 554)
SECOND = (564, 554)
APPROVE = (620, 505)  # the question for an administrator
REPLACED = {"anypkg": "/System/bin/anypkg", "apkg": "/System/bin/apkg", "init": "/System/init",
            "compositor": "/System/compositor/compositor", "finder": "/Applications/Finder.app/Finder",
            "libanyui.so": "/Libraries/libanyui.so",
            "anypkg.ico": "/System/media/icons/apps/anypkg.ico"}


def exercise(guest, socket):
    # Before the login, so it is no longer waited for.
    check(b"init: finished an interrupted installation" in guest.log.read_bytes(), "nothing was tidied up")
    guest.open_terminal()

    def package(name, wanted):
        guest.enter(f"/System/bin/anypkg /check/{name}.anypkg &")
        guest.wait(wanted, 60)
        time.sleep(.8)

    with pointer(guest, socket) as mouse:
        def click(x, y, count=1):
            mouse((x, y), *(["left-down", "left-up"] * count), (804, 410))
            time.sleep(.8)

        for name, why in [("Damaged", rb"The signature"), ("Stranger", rb"anyOS does not know the publisher")]:
            package(name, rb"ANYPKG_STOP " + why)
            guest.screenshot(name.lower())
            click(*PRIMARY)
        guest.enter("/applications/finder.app/finder /check")
        guest.wait(rb"first_present tid=.*size=884x552", 45)
        time.sleep(2)
        guest.screenshot("folder")
        click(*HELLO, 2)
        guest.wait(rb"ANYPKG_CONFIRM org.anyos.hello", 60)
        time.sleep(.6)
        guest.screenshot("confirm")
        click(*PRIMARY)
        time.sleep(2)
        guest.screenshot("approval")
        click(*APPROVE)
        guest.wait(rb"ANYPKG_INSTALLED /Applications/Hello.app", 90)
        time.sleep(.6)
        guest.screenshot("installed")
        click(*SECOND)
        click(84, 120)  # closes the Finder, the terminal is below
        package("Hello2", rb"ANYPKG_CONFIRM org.anyos.hello")
        guest.screenshot("update")
        click(*PRIMARY)
        time.sleep(2)
        click(*APPROVE)
        guest.wait(rb"ANYPKG_INSTALLED /Applications/Hello.app", 90)
        click(*SECOND)
        package("Hello", rb"ANYPKG_STOP A newer version")
        click(*PRIMARY)
        # Escape in the middle of copying: the application is not installed.
        package("Large", rb"ANYPKG_CONFIRM org.anyos.large")
        click(*PRIMARY)
        time.sleep(2)
        click(*APPROVE)
        guest.screenshot("copying")
        guest.key("esc")
        guest.wait(rb"ANYPKG_STOP The installation was cancelled", 60)
        time.sleep(.6)
        guest.screenshot("cancelled")
        guest.key("esc")
        check(b"ANYPKG_INSTALLED /Applications/Large.app" not in guest.log.read_bytes(), "installed after Escape")
    guest.enter("sudo ls -a /Applications")
    guest.key("ret")
    time.sleep(2)
    guest.screenshot("applications")
    # apkg finds the archives in its cache.
    guest.enter("sudo apkg install good -y")
    guest.key("ret")
    time.sleep(4)
    guest.enter("sudo apkg install bad -y")
    guest.key("ret")
    time.sleep(4)
    guest.screenshot("apkg")
    guest.enter("clear; cat /System/good.txt; ls /System/bad.txt /System/bad2.txt")
    time.sleep(2)
    guest.screenshot("apkg-files")
    print("PASS see the pictures")


HELLO = (337, 256)


def files(out, calculator, make):
    """Keys, packages and what an interruption left behind."""
    def run(*words):
        return subprocess.run([make, *map(str, words)], check=True, capture_output=True, text=True).stdout.strip()

    rights = next(l for l in (calculator / "Info.conf").read_text().splitlines() if l.startswith("capabilities="))
    root, own, other = (run("key", out / f"{n}.key") for n in ("root", "own", "other"))
    text = out / "publishers.txt"
    text.write_text(f"anypkg-publishers 1\nserial 1\npublisher {own} org.anyos.* - anyOS\n")
    run("publishers", text, out / "root.key", out / "publishers")
    (out / "roots").write_text(root + "\n")
    put = [(out / "publishers", "/System/etc/packages/publishers"), (out / "roots", "/System/etc/packages/roots")]
    for name, version, key in [("Hello", "1.0", "own"), ("Hello2", "1.1", "own"), ("Stranger", "1.0", "other"),
                               ("Large", "1.0", "own")]:
        title = "Large" if name == "Large" else "Hello"
        app = out / name / f"{title}.app"
        app.mkdir(parents=True)
        (app / "Info.conf").write_text(f"id=org.anyos.{title.lower()}\nname={title}\nexec={title}\nversion={version}\n{rights}\n")
        (app / title).write_bytes((calculator / "Calculator").read_bytes())
        (app / "Icon.ico").write_bytes((SOURCE / "apps/calc/Icon.ico").read_bytes())
        if name == "Large":  # enough to press a key while it is copied
            (app / "data.bin").write_bytes(os.urandom(256 << 20))
        run("build", app, out / f"{key}.key", out / f"{name}.anypkg", "--publisher", "anyOS", "--system", "0.5")
        put.append((out / f"{name}.anypkg", f"/check/{name}.anypkg"))
    data = bytearray((out / "Hello.anypkg").read_bytes())
    data[60] ^= 1
    (out / "Damaged.anypkg").write_bytes(data)
    put += [(out / "Damaged.anypkg", "/check/Damaged.anypkg"),
            (out / "roots", "/Applications/.anypkg-7-Gone.new/part")]
    index = {"repository": "test", "packages": []}
    for name, inside in [("good", {"System/good.txt": "good\n"}),
                         ("bad", {"System/bad.txt": "bad\n", "../System/bad2.txt": "bad\n"})]:
        import io
        import tarfile
        path = out / f"{name}-1.0.0.tar.gz"
        with tarfile.open(path, "w:gz", format=tarfile.USTAR_FORMAT) as tar:
            for file, content in {"pkg.json": "{}", **{f"files/{k}": v for k, v in inside.items()}}.items():
                entry = tarfile.TarInfo(f"{name}-1.0.0/{file}")
                entry.size = len(content)
                tar.addfile(entry, io.BytesIO(content.encode()))
        index["packages"].append({"name": name, "version": "1.0.0", "filename": path.name, "size": path.stat().st_size,
                                  "md5": hashlib.md5(path.read_bytes()).hexdigest(), "arch": "x86_64"})
        put.append((path, f"/System/etc/apkg/cache/{path.name}"))
    (out / "index.json").write_text(json.dumps(index))
    return put + [(out / "index.json", "/System/etc/apkg/index.json")]


def main():
    cli = parser()
    cli.add_argument("--user", type=Path, required=True)
    cli.add_argument("--make", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    user = args.user.resolve(strict=True)
    disk = args.output / "test.qcow2"
    put = files(args.output, base / "sysroot/Applications/Calculator.app", args.make.resolve(strict=True))
    overlay(base, disk, [*((user / name, place) for name, place in REPLACED.items()), *put])
    if args.kernel:
        flat = args.output / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    socket = str(args.output / "q")
    with boot(args, disk, fresh=True, qmp=socket, cpus=2, online=False, standard_user=True) as guest:
        exercise(guest, socket)


if __name__ == "__main__":
    main()
