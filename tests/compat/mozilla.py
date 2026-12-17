#!/usr/bin/env python3
"""Verify Debian Firefox ESR and Thunderbird in disposable anyOS guests."""
from copy import copy
import re
import shutil
import subprocess
import time

from linux_chrome import PROBE_HTML, await_marker, check_browser
from linux_gui import BLUE, HERE, RED, boot, check, parser, stage
from selfhost.extract import extract

APPS = {"firefox-esr": "Firefox ESR", "thunderbird": "Thunderbird"}


def prepare(root, opt):
    subprocess.run(["cc", "-O2", "-static", "-pthread", HERE / "linux_workers.c",
                    "-o", opt / "workers"], check=True)
    (opt / "probe.html").write_text(PROBE_HTML)
    shutil.copyfile(HERE / "chrome_demo.html", opt / "demo.html")


def install(args):
    disk = stage(args, prepare)
    with boot(args, disk, install=True) as guest:
        for package, name in APPS.items():
            output = guest.command("lxe apt install -y " + package, 1800)
            check(f"lxe: installed /Applications/{name}.app".encode() in output,
                  f"Missing desktop import for {package}")
            output = guest.command(f"lxe run --user /usr/bin/{package} --version")
            version = re.search(rb"Mozilla (?:Firefox|Thunderbird) [0-9.]+(?:esr)?", output)
            check(version and name.split()[0].encode() in version[0], f"Missing {name} version")
            print(version[0].decode(), flush=True)
        guest.command("lxe apps")
        check(b"LXE_WORKERS_OK" in guest.command("lxe run --user /opt/workers"),
              "Worker creation or join failed")
        guest.enter("sync")
        time.sleep(3)
    return disk


def check_bundles(args, disk):
    for package, name in APPS.items():
        dest = args.output / package
        dest.mkdir(exist_ok=True)
        for file in ("Info.conf", "Launch", "Icon.ico"):
            extract(disk, f"/Applications/{name}.app/{file}", dest / file)
            check((dest / file).stat().st_size > 0, f"Empty {file} for {name}")
        check(f"lxe_desktop={package}.desktop" in (dest / "Info.conf").read_text(),
              f"Wrong desktop ID for {name}")
        print("Finder installation PASS", name, flush=True)


def firefox(guest, offset):
    guest.enter("lxe gui firefox-esr /opt/probe.html")
    await_marker(guest, offset, "page", RED)
    guest.key("spc")
    await_marker(guest, offset, "javascript", BLUE)
    guest.key("tab")
    guest.key("ret")
    await_marker(guest, offset, "link", bytes.fromhex("2a63bd"), control=False)
    # Firefox can offer to translate this German sample on first launch.
    guest.key("esc")
    for key in "lxe":
        guest.key(key)
    await_marker(guest, offset, "filtered", bytes.fromhex("137760"), control=False)
    guest.key("tab")
    for _ in range(4):
        guest.key("pgdn")
        time.sleep(.45)
    await_marker(guest, offset, "summary", bytes.fromhex("594487"), control=False)
    print("Firefox local page, JS, navigation, filter and scrolling PASS", flush=True)


def thunderbird(guest, offset):
    guest.enter("lxe gui thunderbird")
    # The account setup illustration and blue outline of the first input
    # are distinct from an empty white window. Observe the name field on
    # the standard 1024x768 test desktop, without entering any account data.
    path = guest.log.with_suffix(".ppm")

    def frame():
        check_browser(guest, offset)
        guest.send(f'screendump "{path}"')
        data = path.read_bytes()
        header = b"P6\n1024 768\n255\n"
        check(data.startswith(header), "unexpected test display size")
        return data[len(header):]

    def name_visible(data):
        # Require dark glyphs across the full width of the sample name.
        # The placeholder is gray and a blinking caret spans one column.
        columns = set()
        for y in range(337, 360):
            for x in range(108, 158):
                i = (1024 * y + x) * 3
                if max(data[i:i+3]) < 130:
                    columns.add(x)
        return len(columns) >= 24 and max(columns) >= 146

    try:
        for _ in range(360):
            data = frame()
            if (data.count(bytes.fromhex("cde7f8")) > 1000
                    and data.count(bytes.fromhex("05a7eb")) > 500
                    and data.count(bytes.fromhex("3584e4")) > 800):
                break
            time.sleep(.25)
        else:
            guest.screenshot("setup-failed")
            raise TimeoutError("Thunderbird did not display the initial setup form")
        guest.screenshot("setup")
        check(not name_visible(frame()), "unexpected text before typing")
        for key in ("a", "n", "z", "o", "s"):  # German keyboard layout
            guest.key(key)
        for _ in range(60):
            if name_visible(frame()):
                break
            time.sleep(.25)
        else:
            raise TimeoutError("Thunderbird name field did not respond")
        guest.screenshot("typing")
        print("Thunderbird setup and name entry PASS", flush=True)
    finally:
        path.unlink(missing_ok=True)
    guest.key("ctrl-q")
    output = guest.wait(guest.done, 60)
    check(not re.search(rb"EXCEPTION:|Thread Crash Report|###!!! ABORT", output),
          "Thunderbird failed during shutdown")
    print("Thunderbird exit PASS", flush=True)


def verify(args, disk):
    # Both launches start with a clean profile on a restricted network.
    for run in (firefox, thunderbird):
        snapshot = copy(args)
        snapshot.output = args.output / run.__name__
        snapshot.output.mkdir(exist_ok=True)
        with boot(snapshot, disk) as guest:
            run(guest, guest.log.stat().st_size)


def main():
    cli = parser()
    cli.add_argument("--install-only", action="store_true", help="Only check the packages and Finder bundles")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image.resolve() if args.image else install(args)
    check_bundles(args, disk)
    if not args.install_only:
        verify(args, disk)


if __name__ == "__main__":
    main()
