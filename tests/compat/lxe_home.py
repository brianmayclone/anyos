#!/usr/bin/env python3
"""Home folders of Linux programs from Terminal, before and after an update.

In older versions the programs of all accounts used /root. Here root restores
that state, with settings of an account. After a restart they are in the home
folder of that account, and programs of root run nothing of them.
"""
from pathlib import Path
import re
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import Guest
from lxe_shared_install import Machine, ROOTFS
from overlay_files import inject_esp_kernel

MANY = 400
SHELL = "lxe run /bin/bash -i -c id"


def main():
    options = parser()  # --kernel takes a flat kernel here.
    options.description = __doc__
    args = options.parse_args()
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    args.nvme = True
    changed = [((args.build / f"sysroot/System/bin/{name}").resolve(strict=True), f"/System/bin/{name}")
               for name in ("lxe", "lxed")]
    for name in ("account", "root"):
        (args.root / name).write_text(f"echo SETTINGS-OF-{name.upper()}\n")
        changed.append((args.root / name, f"/{name}.rc"))
    if args.kernel:
        changed.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    disk = args.root / "home.qcow2"
    base = (ROOT / "current").resolve()
    overlay(base, disk, changed)
    if args.kernel:
        inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve())
    machine = Machine(args, disk)

    def before(work):
        # lxed closes the folder at the next start, so root leaves the files of
        # the account as well.
        for command in (f"chmod 0xFFF {ROOTFS}/root", f"cp /root.rc {ROOTFS}/root/.profile",
                        f"cp /account.rc {ROOTFS}/root/.bashrc", f"chown 1000:1000 {ROOTFS}/root/.bashrc"):
            work.guest.command("/System/bin/" + command)
        result = work.guest.command(f"/System/bin/stat {ROOTFS}/root/.bashrc")
        assert re.search(rb"Uid: 1000\b", result), result[-400:]
        # The computer is switched off without a shutdown.
        work.guest.command("/System/bin/sync")

    def as_root(work):
        for command in (SHELL, "lxe run /bin/bash -l -c id"):
            result = work.guest.command(command)
            assert b"uid=0(root)" in result and b"SETTINGS-OF" not in result, result[-600:]
        result = work.guest.command("lxe run /usr/bin/find /root -printf %p:%m:%u:")
        assert b"/root:700:root:" in result and b"/root/older-files/.profile:" in result, result[-600:]
        assert b"/root/.profile:" not in result and b"/root/.bashrc:" not in result, result[-600:]

    def as_account(work):
        result = work.guest.command(SHELL)
        assert b"SETTINGS-OF-ACCOUNT" in result and b"uid=1000" in result, result[-600:]
        result = work.guest.command("lxe run /usr/bin/env")
        assert re.search(rb"HOME=/home/lxe-1000\r?\n", result) and b"USER=lxe-1000" in result, result[-600:]
        work.guest.offset = work.guest.log.stat().st_size
        work.guest.enter(f"/System/bin/cp /account.rc {ROOTFS}/root/.bashrc")
        work.guest.wait(rb"exit: tid=\d+ parent=\d+ code=[1-9]")

    def interrupt(work):
        # As if the computer went off after the folder was closed.
        work.guest.command(f"/System/bin/cp /root.rc {ROOTFS}/root/.bashrc")
        work.guest.command(f"/System/bin/chmod 500 {ROOTFS}/root")
        work.guest.command("/System/bin/sync")

    def resumed(work):
        as_root(work)
        result = work.guest.command("lxe run /usr/bin/find /root -printf %p:%m:%u:")
        assert b"/root/older-files/.bashrc:" in result, result[-600:]

    def many(work):
        # The shell of Linux is quicker than one command for each file.
        script = (f"for i in {{1..{MANY}}}; do echo $i > /root/f$i; done; echo own > /root/kept; "
                  "chown 1000:1000 /root/f*; ls /root | wc -l")
        work.guest.command(f"lxe run /bin/bash -c '{script}'", timeout=300)
        work.guest.command(f"/System/bin/chmod 0xFFF {ROOTFS}/root")
        work.guest.command("/System/bin/sync")

    def cut(number, delay):
        """Switch the computer off while lxed moves the files."""
        args.output = args.root / f"cut-{number}"
        args.output.mkdir()
        login = Guest.login

        def watch(guest, *_, **__):
            guest.wait(rb"\[UEFI\] Framebuffer:")
            time.sleep(1)
            guest.key("v")  # Without it the log ends early.
            guest.wait(rb"lxed: started")
            time.sleep(delay)

        Guest.login = watch
        try:
            with tempfile.TemporaryDirectory() as sockets, \
                    boot(args, disk, install=True, fresh=True, qmp=sockets + "/qmp") as guest:
                guest.process.kill()
                guest.process.wait()
        finally:
            Guest.login = login
        return b"lxed: moved" in (args.output / "install.log").read_bytes()

    def complete(work):
        # The start that came to the end, either the last cut or this one.
        logs = [args.root / f"cut-{n}/install.log" for n in range(3)] + [work.guest.log]
        moved = [int(n) for log in logs if log.exists() for n in re.findall(rb"lxed: moved (\d+) entries", log.read_bytes())]
        print("moved after the interruptions:", moved, flush=True)
        script = ("cd /home/lxe-1000; n=0; for f in f*; do [ f$(cat $f) = $f ] && n=$((n+1)); done; "
                  "echo right=$n all=$(ls | wc -l) root=$(ls -A /root) mode=$(stat -c %a /root)")
        result = work.guest.command(f"lxe run /bin/bash -c '{script}'", timeout=300)
        assert f"right={MANY} ".encode() in result and b"root=older-files mode=700" in result, result[-600:]
        assert len(moved) == 1 and 0 < moved[0] < MANY + 1, "no interruption in the middle"

    for uid, step in ((0, before), (0, as_root), (1000, as_account), (0, interrupt), (0, resumed)):
        machine.use(uid, step)
        print("PASS", step.__name__, flush=True)
    machine.use(0, many)
    for number, delay in enumerate((.3, .8, 1.5)):
        if cut(number, delay):
            print("finished before the interruption", number, flush=True)
            break
    machine.use(0, complete)
    print("PASS complete", flush=True)


if __name__ == "__main__":
    main()
