#!/usr/bin/env python3
"""Install one reviewed Linux vendor desktop in a disposable anyOS guest."""
from pathlib import Path
import re
import shutil
import time

from linux_gui import boot, parser, stage
from run import check
from selfhost.extract import extract

APPS = {
    "code": ("Visual Studio Code", "com.microsoft.VSCode.desktop"),
    "claude-desktop": ("Claude", "com.anthropic.Claude.desktop"),
    "chatgpt": ("ChatGPT", "chatgpt.desktop"),
}


def main():
    cli = parser()
    cli.add_argument("package", choices=APPS)
    cli.add_argument("--deb", type=Path, help="Local copy of the exact reviewed vendor package")
    cli.add_argument("--launch", action="store_true", help="Exercise the desktop entry offline")
    args = cli.parse_args()
    # Allow for the local original, verified staging copy, APT cache,
    # shared runtime and the 1.5 GiB ChatGPT payload.
    args.image_size = 6144
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    name, desktop_id = APPS[args.package]
    check(not args.image, "Use a fresh image for installation")

    def prepare(root, opt):
        if args.deb:
            shutil.copyfile(args.deb, root / "vendor.deb")

    disk = stage(args, prepare)
    with boot(args, disk, install=True) as guest:
        suffix = " /vendor.deb" if args.deb else ""
        guest.enter(f"lxe desktop-install {args.package}{suffix}")
        result = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), 1800)
        guest.screenshot("installation")
        check(b"lxe: desktop package " + args.package.encode() in result,
              "Vendor package installation failed")
        guest.command("lxe apps")
        if args.package == "code":
            version = guest.command("lxe run /usr/local/bin/lxe-user /bin/sh /usr/bin/code --version")
            check(re.search(rb"(?m)^\d+\.\d+\.\d+\r?$", version)
                  and b"x64" in version and b"not found" not in version,
                  "Visual Studio Code CLI did not report its x64 version")
            print("Visual Studio Code CLI PASS", flush=True)
        guest.enter("sync")
        time.sleep(3)
    bundle = "/Applications/" + name + ".app/"
    for file in ("Info.conf", "Launch", "Icon.ico"):
        extract(disk, bundle + file, args.output / file)
        check((args.output / file).stat().st_size > 0, f"Empty {file}")
    check("lxe_desktop=" + desktop_id in (args.output / "Info.conf").read_text(),
          "Wrong desktop ID")
    print("Finder installation PASS", name, flush=True)
    if args.launch:
        with boot(args, disk) as guest:
            # The Microsoft CLI is a shell wrapper. Exercise the same ELF
            # executable as the desktop entry without invoking the CLI.
            command = "--user /usr/share/code/code" if args.package == "code" else args.package
            guest.enter("lxe gui " + command)
            time.sleep(35)
            guest.screenshot("startup")
            log = guest.log.read_bytes()
            launcher = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", log)
            check(launcher and re.search(rb"first_present tid=" + launcher[1] + rb" win=", log),
                  "No X11 window observed")
            check(not re.search(rb"lxe exit: tid=" + launcher[1] + rb" parent=", log),
                  "X11 launcher exited during startup")
            print("Offline window PASS", name, flush=True)


if __name__ == "__main__":
    main()
