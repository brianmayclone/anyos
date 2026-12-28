#!/usr/bin/env python3
"""The folders that MXE keeps for a user are closed to all other accounts.

Earlier versions left /Users/root and its Library open to all. Here root restores
that state, an account puts its own files there, and root starts a Mac program.
Then these files are set aside, and the account gets no further.
"""
import os
from pathlib import Path
import re

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/private")
from common_base import DISK, ROOT, overlay
from linux_gui import parser
from lxe_shared_install import Machine

BIN = "/System/bin/"
HOME = "/Users/root"
LIBRARY = f"{HOME}/Library"
INNER = [f"{LIBRARY}/{name}" for name in ("Caches", "Logs", "Preferences")]
WORK = f"{LIBRARY}/Caches/org.anyos.mxe/work"
ASIDE = f"{HOME}/From other accounts"
PROGRAM = "/Users/Shared/mxe/program"
MARK = "/Users/Shared/mxe/mark.txt"
# Folders of the account itself, and what MXE creates in them.
OWN = ["Library", "Library/Caches", "Library/Preferences", "Library/Caches/org.anyos.mxe"]


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
    cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
    cli.add_argument("--program", type=Path, required=True, help="a Mac program without windows, like tests/mxe/quick.c")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    args = cli.parse_args()
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    mark = args.root / "mark.txt"
    mark.write_text("FROM-ANOTHER-ACCOUNT\n")
    disk = args.root / "private.qcow2"
    overlay(args.base.resolve(strict=True), disk, [
        (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), BIN + "mxe"),
        (args.program.resolve(strict=True), PROGRAM), (mark, MARK)])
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
                        f"cp {MARK} {INNER[2]}/b.plist", f"ln -s /Users/Shared {LIBRARY}/Fonts"):
            work.guest.command(BIN + command)
        work.guest.command(BIN + "sync")

    def root_starts_a_program(work):
        work.guest.command(f"mxe run {PROGRAM}", timeout=180)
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
        _, out = attempt(work, "ls /Users")
        name = next(n for n in re.findall(rb"[a-z][a-z0-9_-]+", out.split(b"/Users", 1)[-1]) if rights(work, f"/Users/{n.decode()}")[0] not in (None,)
                    and rights(work, f"/Users/{n.decode()}")[0][0] == 1000).decode()
        for folder in OWN:
            found, out = rights(work, f"/Users/{name}/{folder}")
            expect(found and found[0] == 1000 and closed(found[1]), f"own {folder} is closed: {found}", out)
        work.guest.command(BIN + "sync")

    def nothing_changed(work):
        for path in (f"{LIBRARY}/kept.txt", LIBRARY):
            found, out = rights(work, path)
            expect(found and found[0] == 0, f"{path} is still there", out)
        for path in (f"{INNER[2]}/c.plist", f"{LIBRARY}/LaunchAgents", f"{HOME}/d", "/Users/Shared/taken"):
            found, out = rights(work, path)
            expect(found is None, f"{path} was not created", out)

    for uid, step in ((0, before), (1000, account_gets_in), (0, root_starts_a_program), (1000, account_stays_out), (0, nothing_changed)):
        print("==", step.__name__, flush=True)
        machine.use(uid, step)
    if failures:
        raise SystemExit(f"{len(failures)} failed")


def closed(mode):
    """`stat` shows the native rights or those of Unix."""
    return mode.lower() in ("0xf00", "f00", "700", "0700", "drwx------", "rwx------")


if __name__ == "__main__":
    main()
