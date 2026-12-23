#!/usr/bin/env python3
"""Install one reviewed Linux vendor desktop in a disposable anyOS guest."""
from pathlib import Path
import re
import subprocess
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check
from selfhost.extract import extract

APPS = {
    "code": ("Visual Studio Code", "com.microsoft.VSCode.desktop"),
    "claude-desktop": ("Claude", "com.anthropic.Claude.desktop"),
    "claude-code": ("Claude Code", "claude-code.desktop"),
    "chatgpt": ("ChatGPT", "chatgpt.desktop"),
}


def check_startup(package, log):
    launcher = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", log)
    check(launcher and re.search(rb"first_present tid=" + launcher[1] + rb" win=", log),
          "No X11 window observed")
    check(not re.search(rb"lxe exit: tid=" + launcher[1] + rb" parent=", log),
          "X11 launcher exited during startup")
    if package == "chatgpt":
        check(b"Desktop startup policy read failed" not in log,
              "ChatGPT startup policy failed; the visible window may be an error dialog")


def launch(args, disk):
    with boot(args, disk, online=args.online) as guest:
        # The Microsoft CLI is a shell wrapper. Exercise the same ELF
        # executable as the desktop entry without invoking the CLI.
        command = "--user /usr/share/code/code" if args.package == "code" else args.package
        guest.enter("lxe gui " + command)
        time.sleep(35)
        guest.screenshot("startup")
        log = guest.log.read_bytes()
        check_startup(args.package, log)
        print("Window smoke test PASS", APPS[args.package][0], flush=True)


def main():
    cli = parser()
    cli.set_defaults(build=ROOT / "current")
    cli.add_argument("package", choices=APPS)
    cli.add_argument("--deb", type=Path, help="Local copy of the exact reviewed vendor package")
    cli.add_argument("--launch", action="store_true", help="Exercise the desktop entry in a snapshot")
    cli.add_argument("--online", action="store_true", help="Allow outbound network access during launch")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    name, desktop_id = APPS[args.package]
    if args.launch and args.package == "claude-code":
        cli.error("claude-code opens in Terminal, --launch checks for an X11 window")
    if args.online and not args.launch:
        cli.error("--online requires --launch")
    if args.image and (not args.launch or args.deb):
        cli.error("--image is for launch only. Use --launch without --deb")
    check(not args.kernel, "a shared base pins its kernel")
    if args.image:
        return launch(args, args.image)
    disk = args.output / "guest.qcow2"
    overlay(args.build, disk, [(args.deb.resolve(strict=True), "/vendor.deb")] if args.deb else [])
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
    # The exFAT reader expects raw GPT sectors. Flatten only for inspection
    # after shutdown, then release the sparse temporary file before reboot.
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        raw = Path(work) / "inspection.img"
        subprocess.run(["qemu-img", "convert", "-f", "qcow2", "-O", "raw", disk, raw], check=True)
        for file in ("Info.conf", "Launch", "Icon.ico"):
            extract(raw, bundle + file, args.output / file)
            check((args.output / file).stat().st_size > 0, f"Empty {file}")
    check("lxe_desktop=" + desktop_id in (args.output / "Info.conf").read_text(),
          "Wrong desktop ID")
    print("Finder installation PASS", name, flush=True)
    if args.launch:
        launch(args, disk)


if __name__ == "__main__":
    main()
