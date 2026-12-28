#!/usr/bin/env python3
"""Linux programs of an administrator have a user of their own. The folder that
older versions gave to user 1000 changes once, also after an interruption, and
nothing gets lost if that fails. --build has to hold the system to test."""
import filecmp
import mmap
from pathlib import Path
import subprocess
import tempfile
import time

from common_base import KERNEL, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

LINUX = "/System/var/lxe/rootfs"
# As an older version left it, and files with a second name in and outside.
OLD = """set -e
cd /home/lxe-0
rm -rf ..?* .[!.]* *
mkdir -p a/b .config
echo deep > a/b/file
ln a/b/file a/twin
echo shared > both
ln both /var/tmp/outside
ln -s /etc/passwd link
echo root > of-root
echo other > of-other
echo '#!/bin/sh' > script
chmod 755 script
chmod 600 a/b/file
chown -Rh 1000:1000 .
chown 0:0 of-root
chown 1001:1001 of-other
stat -c 'before %n %u %a' . a/b/file both
sync
"""
CHECK = """cd /home/lxe-0 || exit 1
echo user $(id -u) $(id -un) $HOME
echo left $(find . /home/lxe-0 -uid 1000 | wc -l)
echo modes $(stat -c %u:%g:%a . a/b/file script)
echo other $(stat -c %u of-other)
echo link $(stat -c %u link) $(readlink link)
echo contents $(cat a/b/file a/twin both)
[ a/b/file -ef a/twin ] && echo twins stay
[ both -ef /var/tmp/outside ] || echo outside is another file
echo outside $(stat -c %u /var/tmp/outside) $(cat /var/tmp/outside)
echo new > a/b/new && ./script && echo usable
"""
EXPECTED = [b"user 59999 lxe-0 /home/lxe-0", b"left 0", b"modes 59999:59999:700 59999:59999:600 59999:59999:755",
            b"other 1001", b"link 59999 /etc/passwd", b"contents deep deep shared", b"twins stay",
            b"outside is another file", b"outside 1000 shared", b"usable"]
# Stopped in the middle: the folder is closed, some files have the new user.
HALF = """set -e
cd /home/lxe-0
chown 1000:1000 a/b/file a/b .config
rm -f both /var/tmp/outside
echo shared > both
ln both /var/tmp/outside
chown 1000:1000 both
chown 0:0 .
chmod 500 .
sync
"""
# Stopped after the first of the two steps that close the folder.
CLOSING = """set -e
cd /home/lxe-0
rm -f both /var/tmp/outside
echo shared > both
ln both /var/tmp/outside
chown -Rh 1000:1000 .
chown 0:0 of-root
chown 1001:1001 of-other
chmod 500 .
sync
"""
# Stopped before the last step: only the owner of the folder is missing.
OPENED = """cd /home/lxe-0 && chown 0:0 . && chmod 700 . && sync
"""
# Too little space for the copy that a file with a name outside needs.
FULL = """cd /home/lxe-0
rm -f both /var/tmp/outside
echo shared > both
head -c 300000000 /dev/zero >> both
ln both /var/tmp/outside
chown 1000:1000 both . || exit 1
free=$(($(stat -f -c '%a * %S' /) / 1048576))
fallocate -l $((free - 100))M /var/tmp/fill || exit 1
sync
echo filled
"""

# A folder that the test damages while the computer is off
DAMAGED = """cd /home/lxe-0 || exit 1
rm -f both /var/tmp/outside
echo shared > both
ln both /var/tmp/outside
mkdir -p outer-folder/inner-folder
echo lost > damaged-file-1
chown 1000:1000 both damaged-file-1 outer-folder outer-folder/inner-folder . || exit 1
sync
echo damaged is ready
"""
# Started for the first time after the start of the computer, lxed begins the change.
SERVICE, LATER = "/System/bin/lxed", "/System/bin/lxed-later"


def entries(data, name):
    """Where the entry sets of this name are in the image of a disk."""
    text, at = name.encode("utf-16-le"), 0
    while (at := data.find(text, at)) >= 0:
        start = at - 66
        if start >= 0 and data[start] == 0x85 and data[start + 32] == 0xC0 and data[start + 35] == len(name):
            yield start
        at += len(text)


def seal(data, start):
    """Write the checksum of a changed entry set."""
    total = 0
    for i in range((1 + data[start + 1]) * 32):
        if i not in (2, 3):
            total = ((total << 15 | total >> 1) + data[start + i]) & 0xFFFF
    data[start + 2:start + 4] = total.to_bytes(2, "little")


def damage(disk):
    """A name that leads nowhere, and a folder that contains itself."""
    with disk.open("r+b") as file, mmap.mmap(file.fileno(), 0) as data:
        outer = {bytes(data[start + 52:start + 56]) for start in entries(data, "outer-folder")}
        check(len(outer) == 1, f"the outer folder has {len(outer)} places")
        inner, names = list(entries(data, "inner-folder")), list(entries(data, "damaged-file-1"))
        check(inner and names, "nothing to damage")
        for start in inner:
            data[start + 52:start + 56] = next(iter(outer))
            seal(data, start)
        for start in names:
            data[start + 66:start + 68] = "/".encode("utf-16-le")
            seal(data, start)


def newer(system, before):
    """Programs and libraries that differ from the older base. They only work
    together, so replace them all, but not accounts and other environments."""
    other = ("/boot/", "/Libraries/sources/", "/Libraries/system/src/", "/System/users/", "/System/var/",
             "/System/mxe/", "/System/axe/", "/System/share/wxe/", "/System/share/avm/", "/Applications/Forger.app/")
    for path in sorted(system.rglob("*")):
        name = "/" + str(path.relative_to(system))
        if name.startswith(other) or path.is_symlink() or not path.is_file():
            continue
        old = before / name[1:]
        if not old.is_file() or not filecmp.cmp(path, old, False):
            yield path, name


def prepare(args, scripts, programs=()):
    """A disk with the system of --build and these scripts in /opt."""
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    build = args.build.resolve(strict=True)
    base, disk = (ROOT / "current").resolve(strict=True), out / "test.qcow2"
    files = [*newer(build / "sysroot", base / "sysroot"), *programs]
    for name, text in scripts.items():
        path = out / f"{name}.sh"
        path.write_text(text)
        files.append((path, f"{LINUX}/opt/{name}.sh"))
    kernel = args.kernel.resolve(strict=True) if args.kernel else out / "kernel.bin"
    if not args.kernel:
        subprocess.run(["objcopy", "-O", "binary", build / KERNEL, kernel], check=True)
    overlay(base, disk, files + [(kernel, "/System/kernel.bin")])
    inject_esp_kernel((base / "anyos-uefi.img").resolve(), disk, kernel)
    args.persistent_overlay = True
    return disk


def main():
    args = parser().parse_args()
    with tempfile.TemporaryDirectory() as folder:
        probe = Path(folder) / "linux_admin_private"
        subprocess.run(["cc", "-static", "-O2", "-Wall", Path(__file__).with_name("linux_admin_private.c"), "-o", probe], check=True)
        disk = prepare(args, {"old": OLD, "check": CHECK, "half": HALF, "closing": CLOSING, "opened": OPENED, "full": FULL, "damaged": DAMAGED},
                       [(probe, f"{LINUX}/opt/linux_admin_private")])

    def checked(guest):
        text = guest.command("lxe run --user /bin/sh /opt/check.sh", 300).replace(b"\r", b"")
        missing = [line for line in EXPECTED if b"\n" + line + b"\n" not in b"\n" + text]
        check(not missing, f"after the change: {missing} in {text[-1500:]!r}")
        # A program sees files of root as its own, so ask as root.
        text = guest.command("lxe run /usr/bin/stat -c real:%u:%g: /home/lxe-0/of-root")
        check(b"real:0:0:" in text, "a file of root has another owner")

    with boot(args, disk, fresh=True) as guest:
        guest.open_terminal()
        guest.command("lxe run --user /bin/true")
        guest.enter("lxe gui --user /opt/linux_admin_private --hold")
        guest.wait(rb"linux_admin_private: (holding|FAIL)", 60)
        guest.open_terminal()
        text = guest.command("lxe run --user /opt/linux_admin_private --sandboxed", 300)
        check(b"linux_admin_private: PASS" in text, "no windows for a program in a container")
        print("PASS programs in a container open windows", flush=True)
        text = guest.command("lxe run /opt/linux_admin_private --attack", 300)
        check(b"linux_admin_private: PASS" in text and b"FAIL" not in guest.log.read_bytes(), "another account reaches the program")
        print("PASS another account reaches nothing of the administrator", flush=True)
        guest.enter("killall lxegui")
        guest.wait(rb"lxe gui: application exited", 60)
        time.sleep(3)
        guest.offset = guest.log.stat().st_size  # past the ends of both commands
        check(b"before . 1000 700" in guest.command("lxe run /bin/sh /opt/old.sh"), "the old folder was not set up")
        guest.command("sync")
    states = {"an older version": "half", "an interruption": "closing",
              "an interruption while closing": "opened", "an interruption before the end": "full"}
    for name, following in states.items():
        with boot(args, disk) as guest:
            checked(guest)
            print("PASS the folder is right after", name, flush=True)
            guest.command(f"lxe run /bin/sh /opt/{following}.sh", 300)
            guest.command("sync")
    with boot(args, disk) as guest:
        text = guest.command("lxe run --user /bin/true", 200, expected_status=1)
        check(b"All files are still there" in text, "no message about the full disk")
        size = guest.command(f"ls -l {LINUX}/home/lxe-0")
        check(b"300000007" in size and b"file" in guest.command(f"ls {LINUX}/home/lxe-0/a/b"), "files are missing")
        guest.command(f"rm {LINUX}/var/tmp/fill")
        guest.command("sync")
    with boot(args, disk) as guest:
        text = guest.command("lxe run --user /usr/bin/stat -c now:%s:%u: /home/lxe-0/both", 300)
        check(b"now:300000007:59999:" in text, "not continued with free space")
        print("PASS a full disk keeps all files, and the change goes on later", flush=True)
        check(b"damaged is ready" in guest.command("lxe run /bin/sh /opt/damaged.sh"), "the folder was not set up")
        # So that the test can use the folder before lxed starts
        guest.command(f"mv {SERVICE} {LATER}")
        guest.command("sync")
    damage(disk)
    with boot(args, disk) as guest:
        guest.enter(f"cd {LINUX}/home/lxe-0")  # part of the shell, no program ends
        time.sleep(3)
        guest.command(f"mv {LATER} {SERVICE}")
        guest.command("svc start lxed")
        begin = time.monotonic()
        text = guest.command("lxe run --user /bin/true", 200, expected_status=1)
        check(b"a program still uses files in their folder" in text, "no message about the folder in use")
        print(f"PASS a folder in use gives a message after {time.monotonic() - begin:.0f} s", flush=True)
        guest.enter("cd /")
        time.sleep(3)
        text = guest.command("lxe run --user /usr/bin/stat -c now:%s:%u: /home/lxe-0/both", 200)
        check(b"now:7:59999:" in text, "not continued when nobody uses the folder")
        log = guest.log.read_bytes()
        check(b"cannot be reached and stay as they are" in log, "the damaged names were not noticed")
        text = guest.command("lxe run /usr/bin/stat -c outside:%u: /var/tmp/outside")
        check(b"outside:1000:" in text, "the file outside has another owner")
        print("PASS damaged names do not stop the change", flush=True)


if __name__ == "__main__":
    main()
