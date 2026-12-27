#!/usr/bin/env python3
"""Linux downloads that a user opens in the Finder: packages are installed with
what they need, programs start, and everything else gets an explanation. The
package needs the network."""
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE/Doppelklick")
from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from run import check

PLACE = "/check"
# "Allow" in the question for an administrator, who has no password in the image
ALLOW = (653, 497)
TOOLS = ("lxe", "lxegui", "lxelaunch", "lxeopen", "open")
DESKTOP = """[Desktop Entry]
Type=Application
Name=Anyos Check
Exec=/usr/bin/anyos-check %f
"""
PROGRAM = "#!/bin/sh\necho started\n"


def package(work, version, arch="all", needs="hello"):
    root = work / f"package-{version}-{arch}-{needs}"
    for name, text in {
        "DEBIAN/control": f"Package: anyos-check\nVersion: {version}\nArchitecture: {arch}\nDepends: {needs}\n"
                          "Maintainer: anyOS <none@example.org>\nDescription: test of an opened package\n",
        "usr/bin/anyos-check": PROGRAM,
        "usr/share/applications/anyos-check.desktop": DESKTOP,
    }.items():
        file = root / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
        file.chmod(0o755 if name.startswith("usr/bin") else 0o644)
    result = work / f"{root.name}.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "-b", root, result], check=True, stdout=subprocess.DEVNULL)
    return result


def program(work, name, image=False):
    source, result = work / f"{name}.c", work / name
    source.write_text('#include <stdio.h>\n#include <stdlib.h>\nint main(void) {\n'
                      ' char p[256]; snprintf(p, sizeof p, "%s/' + name + '-ran", getenv("HOME"));\n'
                      ' FILE *f = fopen(p, "w"); if (!f) return 1;\n'
                      ' fprintf(f, "ran %s", getenv("APPIMAGE_EXTRACT_AND_RUN") ? "unpacked" : "plain"); return fclose(f); }\n')
    subprocess.run(["cc", "-static", "-O1", source, "-o", result], check=True)
    if image:
        data = bytearray(result.read_bytes())
        data[8:11] = b"AI\x02"
        result.write_bytes(data)
    return result


def foreign():
    """A program for ARM64."""
    return b"\x7fELF\x02\x01\x01" + bytes(9) + struct.pack("<HHIQQQIHHHHHH", 2, 183, 1, 0x400000, 64, 0, 0, 64, 56, 0, 0, 0, 0)


def prepare(work):
    """Files in the guest, by their names there."""
    files = {
        "Mein Prüfpaket (1).deb": package(work, "1.0"),
        "Neu.deb": package(work, "1.1"),
        "Fehlt.deb": package(work, "2.0", needs="no-such-package-anyos"),
        "Anderer Prozessor.deb": package(work, "3.0", arch="arm64"),
        "Zeichner Übung.AppImage": program(work, "image", True),
        "Werkzeug für alle": program(work, "tool"),
    }
    for name, data in {"Anderer Computer": foreign(), "Paket.rpm": b"\xed\xab\xee\xdb" + bytes(200),
                       "Kaputt.deb": b"!<arch>\ndebian-binary"}.items():
        files[name] = work / f"data-{len(files)}"
        files[name].write_bytes(data)
    return files


def main():
    cli = parser()
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    work = args.output / "files"
    work.mkdir()
    files = prepare(work)
    # The files of the build go into the shared image, an own image has them.
    base = args.image.resolve(strict=True).parent if args.image else (ROOT / "current").resolve(strict=True)
    disk = args.output / "test.qcow2"
    changed = [(path, f"{PLACE}/{name}") for name, path in files.items()]
    for tool in () if args.image else TOOLS:
        changed.append(((args.build / "sysroot/System/bin" / tool).resolve(strict=True), f"/System/bin/{tool}"))
    scripts = {}
    names = {}
    for index, name in enumerate(files):
        names[name] = f"open{index}"
        scripts[names[name]] = f"/System/bin/open /Users/$USER/Downloads/{name}"
    scripts["copy"] = "".join(f'cp "{PLACE}/{name}" "/Users/$USER/Downloads/{name}"\n' for name in files)
    for name, text in scripts.items():
        script = work / f"{name}.sh"
        script.write_text(text + "\n", encoding="utf-8")
        changed.append((script, f"{PLACE}/{name}.sh"))
    if args.kernel:
        changed.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, changed)
    if args.kernel:
        inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve(strict=True))
    with tempfile.TemporaryDirectory() as sockets, \
            boot(args, disk, fresh=True, online=True, standard_user=True, qmp=f"{sockets}/qmp") as guest, \
            pointer(guest, f"{sockets}/qmp") as mouse:
        time.sleep(4)
        guest.open_terminal()
        guest.command(f"sh {PLACE}/copy.sh", timeout=60)

        def opened(name, wanted, picture, timeout=60):
            print("open", name, flush=True)
            guest.offset = guest.log.stat().st_size
            guest.enter(f"sh {PLACE}/{names[name]}.sh")
            guest.wait(wanted, timeout)
            time.sleep(1.5)
            guest.screenshot(picture)

        def allow(picture):
            time.sleep(4)
            guest.screenshot(picture)
            mouse(ALLOW, "left-down", "left-up")

        def linux(command, *texts):
            guest.offset = guest.log.stat().st_size
            guest.enter(f"lxe run --user {command}")
            out = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 60)
            for text in texts:
                check(text.encode() in out, f"{command}: {out[-700:]!r}")
            print("PASS", command, flush=True)

        def refused(name, picture):
            opened(name, b"LXEOPEN_STOP", picture)
            guest.key("ret")
            time.sleep(1)
            print("PASS", name, "gets an explanation", flush=True)

        for name, picture in [("Paket.rpm", "rpm"), ("Kaputt.deb", "damaged"), ("Anderer Computer", "arm-program"),
                              ("Anderer Prozessor.deb", "arm-package")]:
            refused(name, picture)
        opened("Mein Prüfpaket (1).deb", b"LXEOPEN_CONFIRM anyos-check", "confirm")
        guest.key("ret")
        time.sleep(4)
        guest.key("esc")
        guest.wait(b"LXEOPEN_STOP", 30)
        time.sleep(1)
        guest.screenshot("not-allowed")
        guest.key("ret")
        print("PASS without an administrator nothing is installed", flush=True)
        opened("Mein Prüfpaket (1).deb", b"LXEOPEN_CONFIRM anyos-check", "again")
        guest.key("ret")
        allow("question")
        time.sleep(3)
        guest.screenshot("installing")
        guest.wait(b"LXEOPEN_INSTALLED", 300)
        time.sleep(1)
        guest.screenshot("installed")
        guest.key("esc")
        linux("/usr/bin/dpkg -s anyos-check", "Version: 1.0", "install ok installed")
        linux("/usr/bin/hello", "Hello, world!")
        opened("Neu.deb", b"LXEOPEN_CONFIRM anyos-check", "newer")
        guest.key("ret")
        allow("newer-question")
        guest.wait(b"LXEOPEN_INSTALLED", 300)
        guest.key("esc")
        linux("/usr/bin/dpkg -s anyos-check", "Version: 1.1")
        opened("Fehlt.deb", b"LXEOPEN_CONFIRM anyos-check", "missing-confirm")
        guest.key("ret")
        allow("missing-question")
        guest.wait(b"LXEOPEN_STOP", 300)
        time.sleep(1)
        guest.screenshot("missing")
        guest.key("ret")
        linux("/usr/bin/dpkg -s anyos-check", "Version: 1.1")
        for name, result, text in [("Zeichner Übung.AppImage", "image", "ran unpacked"), ("Werkzeug für alle", "tool", "ran plain")]:
            opened(name, b"LXEOPEN_CONFIRM start", result)
            guest.key("ret")
            time.sleep(8)
            guest.screenshot(result + "-started")
            if result == "tool":  # It runs in a terminal window of its own.
                guest.key("alt-f4")
                time.sleep(1)
            linux(f"/bin/cat /home/lxe-1000/{result}-ran", text)
        guest.offset = guest.log.stat().st_size
        guest.enter("lxe apt remove -y anyos-check")
        allow("remove-question")
        guest.wait(guest.done, 180)
        check(b"panicked" not in guest.log.read_bytes(), "a program ended unexpectedly")
    print("PASS Linux downloads open", flush=True)


if __name__ == "__main__":
    main()
