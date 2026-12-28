#!/usr/bin/env python3
"""The folders that MXE keeps for a user are closed to all other accounts.

Earlier versions left /Users/root and its Library open to all. Here root restores
that state, an account puts its own files there, and root starts a Mac program.
Then these files are set aside, and the account gets no further.
"""
import os
from pathlib import Path
import re
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/private")
from common_base import DISK, ROOT, overlay
from guest_files import read
from linux_gui import parser
from lxe_shared_install import Machine
from mac_package import package

BIN = "/System/bin/"
HOME = "/Users/root"
LIBRARY = f"{HOME}/Library"
INNER = [f"{LIBRARY}/{name}" for name in ("Caches", "Logs", "Preferences")]
WORK = f"{LIBRARY}/Caches/org.anyos.mxe/work"
ASIDE = f"{HOME}/From other accounts"
PROGRAM = "/Users/Shared/mxe/program"
MARK = "/Users/Shared/mxe/mark.txt"
PACKAGE = "/Users/Shared/mxe/app.pkg"
APP = "/Applications/Example.app"
MANY = "/Users/Shared/mxe/many"
SWAP = "/Users/Shared/mxe/swap"
OLD = "/Users/Shared/mxe/mxe-before"
# A folder in one that others can replace.
LOOSE = "/Users/Shared/open/home"
# Folders of the account itself, and what MXE creates in them.
OWN = ["Library", "Library/Caches", "Library/Preferences", "Library/Caches/org.anyos.mxe"]


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
    cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
    cli.add_argument("--program", type=Path, required=True, help="a Mac program without windows, like tests/mxe/quick.c")
    cli.add_argument("--many", type=Path, help="program of tests/mxe/many.c, to measure the check of a folder with 100,000 files")
    cli.add_argument("--swap", type=Path, help="program of tests/mxe/swap.c, to change a package while it is installed")
    cli.add_argument("--before", type=Path, help="the mxe command without the protection, to show that --swap works there")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    args = cli.parse_args()
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    mark = args.root / "mark.txt"
    mark.write_text("FROM-ANOTHER-ACCOUNT\n")
    package(args.root / "app.pkg", "Example", args.program.read_bytes(), [])
    extra = [(args.many.resolve(strict=True), MANY)] if args.many else []
    versions = [("Before", args.before, OLD), ("After", args.command, BIN + "mxe")] if args.swap else []
    versions = [version for version in versions if version[1]]
    # Long enough to change it, and the same everywhere, so any place will do.
    large = args.program.read_bytes() + b"A" * (64 << 20)
    for name, _, _ in versions:
        package(args.root / f"{name}.pkg", name, large, [])
        extra.append((args.root / f"{name}.pkg", f"/Users/Shared/mxe/{name}.pkg"))
    if args.swap:
        extra.append((args.swap.resolve(strict=True), SWAP))
    if args.before:
        extra.append((args.before.resolve(strict=True), OLD))
    disk = args.root / "private.qcow2"
    overlay(args.base.resolve(strict=True), disk, [
        (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), BIN + "mxe"),
        (args.program.resolve(strict=True), PROGRAM), (mark, MARK), (args.root / "app.pkg", PACKAGE), *extra])
    machine = Machine(args, disk)
    failures = []

    def expect(good, what, seen=b""):
        print("PASS" if good else "FAIL", what, flush=True)
        if not good:
            print(seen[-500:].decode(errors="replace"), flush=True)
            failures.append(what)

    def attempt(work, command):
        """Whether the command says that it worked, and its output."""
        guest = work.guest
        guest.offset = guest.log.stat().st_size
        guest.enter(BIN + command)
        out = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 60)
        return int(re.findall(rb"code=(\d+) ", out)[-1]) == 0, out

    def rights(work, path):
        """Owner and mode, None if there is nothing."""
        _, out = attempt(work, f"stat {path}")
        owner, mode = re.search(rb"Uid: (\d+)", out), re.search(rb"Mode: (\S+)", out)
        return (int(owner[1]), mode[1].decode()) if owner and mode else None, out

    def own_home(work):
        _, out = attempt(work, "ls /Users")
        for name in re.findall(rb"[a-z][a-z0-9_-]+", out.split(b"/Users", 1)[-1]):
            found, _ = rights(work, f"/Users/{name.decode()}")
            if found and found[0] == 1000:
                return f"/Users/{name.decode()}"
        raise SystemExit("no home folder")

    def sudo(work, command):
        """The administrator of the test image has no password."""
        guest = work.guest
        guest.offset = guest.log.stat().st_size
        guest.enter(f"sudo {command}")
        time.sleep(3)
        guest.key("ret")
        guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 180)
        time.sleep(3)

    shared = []

    def before(work):
        shared.append(rights(work, "/Users/Shared")[0])
        for path in (HOME, LIBRARY, *INNER):
            work.guest.command(f"{BIN}mkdir {path}")
            work.guest.command(f"{BIN}chmod 0xFFF {path}")
        work.guest.command(f"{BIN}cp {MARK} {LIBRARY}/kept.txt")
        work.guest.command(f"{BIN}cp {MARK} /Users/Shared/of-root.txt")
        work.guest.command(BIN + "sync")

    def account_gets_in(work):
        # Without this the rest would prove nothing.
        for command in (f"mkdir {LIBRARY}/LaunchAgents", f"cp {MARK} {LIBRARY}/LaunchAgents/a.plist",
                        f"cp {MARK} {INNER[2]}/b.plist", f"ln -s /Users/Shared {LIBRARY}/Fonts",
                        "mkdir /Users/Shared/open", f"mkdir {LOOSE}"):
            work.guest.command(BIN + command)
        work.guest.command(BIN + "sync")

    def root_starts_a_program(work):
        out = work.guest.command(f"mxe run {PROGRAM}", timeout=180)
        expect(b"Restart the computer" in out, "it says that running programs can keep files open", out)
        for path in (HOME, LIBRARY, *INNER, f"{LIBRARY}/Caches/org.anyos.mxe"):
            found, out = rights(work, path)
            expect(found and found[0] == 0 and closed(found[1]), f"{path} is closed: {found}", out)
        for path in (f"{LIBRARY}/LaunchAgents", f"{INNER[2]}/b.plist", f"{LIBRARY}/Fonts"):
            found, out = rights(work, path)
            expect(found is None, f"{path} is not used any more", out)
        _, out = attempt(work, f'ls "{ASIDE}"')
        expect(all(name in out for name in (b"LaunchAgents", b"b.plist", b"Fonts")), "nothing was deleted", out)
        found, out = rights(work, f"{LIBRARY}/kept.txt")
        expect(found and found[0] == 0, "files of root stay", out)
        # As if an installation had been killed. No process has this number.
        work.guest.command(f"{BIN}mkdir {WORK}")
        for name in ("get-4000000001", "package-4000000001", "other"):
            work.guest.command(f"{BIN}cp {MARK} {WORK}/{name}")
        work.guest.command(f"mxe run {PROGRAM}", timeout=180)
        for name, stays in (("get-4000000001", False), ("package-4000000001", False), ("other", True)):
            found, out = rights(work, f"{WORK}/{name}")
            expect((found is not None) == stays, f"{name} of an installation that was killed {'stays' if stays else 'is removed'}", out)
        # `HOME` can name a folder that is open on purpose, and the link above led there.
        work.guest.enter("export HOME=/Users/Shared")
        work.guest.command(f"mxe run {PROGRAM}", timeout=180)
        found, out = rights(work, "/Users/Shared")
        expect(found == shared[0], f"/Users/Shared stays as it was: {found}", out)
        # The administrator uses no folder that others can replace.
        work.guest.enter(f"export HOME={LOOSE}")
        work.guest.command(f"mxe run {PROGRAM}", timeout=180)
        found, out = rights(work, f"{LOOSE}/Library")
        expect(found is None, "a folder that others can replace is not used", out)
        work.guest.command(f"mxe install {PACKAGE}", timeout=180)
        work.guest.command(BIN + "sync")

    def account_stays_out(work):
        for command in (f"ls {HOME}", f"ls {LIBRARY}", f"cat {LIBRARY}/kept.txt", f"cp {MARK} {LIBRARY}/kept.txt",
                        f"cp {MARK} {INNER[2]}/c.plist", f"mkdir {LIBRARY}/LaunchAgents", f"mkdir {HOME}/d",
                        f"rm {LIBRARY}/kept.txt", f"mv {LIBRARY} /Users/Shared/taken", f"chmod 777 {LIBRARY}"):
            done, out = attempt(work, command)
            if command.startswith("ls "):
                # It lists nothing, and does not always say why.
                refused = not any(name in out.replace(command.encode(), b"").replace(LIBRARY.encode(), b"") for name in (b"Library", b"Caches"))
            else:
                refused = not done and b"FROM-ANOTHER" not in out
            expect(refused, f"refused: {command}", out)
        # In the folder for all, everybody can delete only their own things.
        for command, works in (("rm /Users/Shared/of-root.txt", False), ("mv /Users/Shared/of-root.txt /Users/Shared/x", False),
                               (f"cp {MARK} /Users/Shared/mine.txt", True), ("rm /Users/Shared/mine.txt", True)):
            done, out = attempt(work, command)
            _, now = attempt(work, "ls /Users/Shared")
            expect(b"of-root.txt" in now and (done or not works), f"{'allowed' if works else 'refused'}: {command}", out + now)
        # Its own folders are as private.
        work.guest.command(f"mxe run {PROGRAM}", timeout=180)
        home = own_home(work)
        for folder in OWN:
            found, out = rights(work, f"{home}/{folder}")
            expect(found and found[0] == 1000 and closed(found[1]), f"own {folder} is closed: {found}", out)
        # `sudo` keeps `HOME`. Nothing in the folder of the account may belong to root then.
        work.guest.command(f"{BIN}rm -r {home}/Library/Logs")
        sudo(work, f"mxe run {PROGRAM}")
        found, out = rights(work, f"{home}/Library/Logs")
        expect(found is None, "sudo does not use the folders of the account", out)
        # What cannot be protected is not used, and the desktop shows why.
        sudo(work, f"chown 1001 {home}/Library")
        work.guest.command(f"{BIN}chmod 0x100 {home}")
        work.guest.offset = work.guest.log.stat().st_size
        work.guest.enter(f"mxe launch {APP}")
        out = work.guest.wait(rb"MXE_LAUNCH_REFUSED Example", 60)
        expect(b"cannot be moved away" in out, "a program with unsafe settings does not start", out)
        time.sleep(3)
        work.guest.screenshot("refused")
        work.guest.offset = work.guest.log.stat().st_size
        work.guest.key("esc")
        work.guest.wait(work.guest.done.replace(b"code=0 ", rb"code=(\d+) "), 60)
        work.guest.command(f"{BIN}chmod 0xF00 {home}")
        done, out = attempt(work, f"mxe launch {APP}")
        expect(done, "it starts again when the folder can be protected", out)
        work.guest.command(BIN + "sync")

    def nothing_changed(work):
        for path in (f"{LIBRARY}/kept.txt", LIBRARY):
            found, out = rights(work, path)
            expect(found and found[0] == 0, f"{path} is still there", out)
        for path in (f"{INNER[2]}/c.plist", f"{LIBRARY}/LaunchAgents", f"{HOME}/d", "/Users/Shared/taken"):
            found, out = rights(work, path)
            expect(found is None, f"{path} was not created", out)

    def large_folder(work):
        """How long the program does not appear while everything is looked at."""
        work.guest.command(f"mxe run {MANY} {LIBRARY}/Caches/many 100000", timeout=900)
        work.guest.command(f"{BIN}chmod 0xFFF {LIBRARY}")
        times = []
        for _ in range(2):
            start = time.monotonic()
            out = work.guest.command(f"mxe run {PROGRAM}", timeout=300)
            times.append(time.monotonic() - start)
            if len(times) == 1:
                expect(b"are checked once" in out or times[0] < 2, "a long check is announced", out)
        print(f"100,000 files: {times[0]:.1f} s with the check, {times[1]:.1f} s without", flush=True)

    def account_changes_a_package(work):
        """The administrator installs while a program of the account runs."""
        for name, _, command in versions:
            guest = work.guest
            start = guest.log.stat().st_size
            guest.enter(f"mxe run {SWAP} 60 /tmp {own_home(work)}/Library/Caches/org.anyos.mxe/work {WORK} &")
            guest.offset = start
            guest.wait(rb"SWAP starts", 60)
            sudo(work, f"{command} install /Users/Shared/mxe/{name}.pkg")
            guest.offset = start
            seen = guest.wait(rb"SWAP seen \d+ written \d+\.", 120)
            print(name, re.findall(rb"SWAP seen.*?\.", seen)[-1].decode(), flush=True)
        work.guest.command(BIN + "sync")

    def check_packages():
        paths = {name: f"/Applications/{name}.app/Contents/MacOS/{name}" for name, _, _ in versions}
        found = read(disk, list(paths.values()))
        for name, path in paths.items():
            data = found.get(path)
            same = data == large
            print(name, "nothing installed" if data is None else f"{len(data)} bytes, {data.count(b'B' * 4096)} blocks of the account", flush=True)
            expect(data is not None and same == (name == "After"),
                   "the package is installed as it was" if name == "After" else "without the protection the account changes the program")

    steps = [(0, before), (1000, account_gets_in), (0, root_starts_a_program), (1000, account_stays_out), (0, nothing_changed)]
    for uid, step in steps + [(0, large_folder)] * bool(args.many):
        print("==", step.__name__, flush=True)
        machine.use(uid, step)
    if versions:
        print("== account_changes_a_package", flush=True)
        machine.use(1000, account_changes_a_package)
        check_packages()
    if failures:
        raise SystemExit(f"{len(failures)} failed")


def closed(mode):
    """`stat` shows the native rights or those of Unix."""
    return mode.lower() in ("0xf00", "f00", "700", "0700", "drwx------", "rwx------")


if __name__ == "__main__":
    main()
