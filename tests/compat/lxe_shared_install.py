"""Several accounts change the same Linux environment, in any order. What they
install belongs to root, and without permission nobody changes it. Offline."""
from pathlib import Path
import re
import subprocess
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import Guest, boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from signed_index import CACHE, entry, sign

ADMIN, FIRST, SECOND = 0, 1000, 1001
ACCOUNTS = [ADMIN, FIRST, SECOND]  # In the order of the login screen.
BUTTON, BLUE = (653, 497), bytes((8, 121, 238))  # "Authorize"
ROOTFS = "/System/var/lxe/rootfs"
SHARED = [("usr/share/lxeprobe", 0o755), ("var/lib/lxeprobe", 0o700), ("opt/lxeprobe", 0o755)]


CLOSED = ("etc/profile.d", "opt", "run", "usr/local/bin", "usr/local/lib", "var", "var/cache", "var/lib", "var/log", "var/spool")


def package(out, name, version):
    root = out / f"{name}-{version}"
    for folder, mode in [("DEBIAN", 0o755), ("etc", 0o755), *SHARED]:
        (root / folder).mkdir(parents=True)
        (root / folder).chmod(mode)
    control = (f"Package: {name}\nVersion: {version}\nArchitecture: all\n"
               f"Maintainer: Test <test@example.invalid>\nDescription: {name}\nInstalled-Size: 4\n")
    (root / "DEBIAN/control").write_text(control)
    for path, mode in files(name):
        (root / path).write_text(f"{name} {version}\n")
        (root / path).chmod(mode)
    (root / f"usr/share/lxeprobe/{name}.link").symlink_to(name)
    # A service with its own user and a folder for its running program.
    script = root / "DEBIAN/postinst"
    script.write_text(f"#!/bin/sh\nadduser --system --group --no-create-home --home /var/lib/{name} {name}\n"
                      f"install -d -o {name} -g {name} -m 0750 /run/{name}\n")
    script.chmod(0o755)
    for folder in root.glob("**/"):
        if folder.relative_to(root).as_posix() not in dict(SHARED):
            folder.chmod(0o755)  # Whatever the umask of the host is.
    archive = out / f"{name}-{version}.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", root, archive],
                   check=True, stdout=subprocess.DEVNULL)
    return archive, entry(control, name, archive.read_bytes())


def files(name):
    return [(f"usr/share/lxeprobe/{name}", 0o644), (f"etc/{name}", 0o640), (f"var/lib/lxeprobe/{name}", 0o600),
            (f"opt/lxeprobe/{name}", 0o644)]


class Machine:
    def __init__(self, args, disk):
        self.args, self.disk, self.last, self.step = args, disk, None, 0

    def use(self, uid, work):
        """Start the computer, sign in with this account and do some work."""
        self.step += 1
        args, last = self.args, self.last
        args.output = args.root / f"{self.disk.stem}-{self.step}"
        args.output.mkdir()
        key = Guest.key

        def pick(guest, name, *rest, **options):
            # The login screen opens the field of the last account by itself.
            if name != "right" or picked:
                return key(guest, name, *rest, **options)
            picked.append(True)
            if last is None:
                moves = ACCOUNTS.index(uid) + 1 if uid else 0
            else:
                key(guest, "esc")
                time.sleep(1.5)
                moves = ACCOUNTS.index(uid) - ACCOUNTS.index(last)
            for _ in range(abs(moves)):
                key(guest, "down" if moves > 0 else "up")
                time.sleep(.3)
            guest.screenshot("account")
            return key(guest, name, *rest, **options)

        picked = []
        Guest.key = pick
        try:
            with tempfile.TemporaryDirectory() as sockets:
                qmp = sockets + "/qmp"
                with boot(args, self.disk, install=True, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
                    user = re.findall(rb"\d+", guest.command("id"))
                    assert str(uid).encode() in user, (uid, user)
                    work(Work(guest, mouse, uid))
        finally:
            Guest.key = key
        self.last = uid


class Work:
    def __init__(self, guest, mouse, uid):
        self.guest, self.mouse, self.uid = guest, mouse, uid

    def lxe(self, command, allow=True):
        """Run a command that asks accounts which are not administrators."""
        guest = self.guest
        if self.uid == ADMIN:
            return guest.command(command, timeout=300)
        guest.offset = guest.log.stat().st_size
        guest.enter(command)
        self.question()
        if allow:
            self.mouse(BUTTON, "left-down", "left-up")
            self.mouse((900, 300))  # The button has another color below the pointer.
        else:
            guest.key("esc")
        result = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 300)
        code = int(re.findall(rb"code=(\d+) ", result)[-1])
        assert (code == 0) == allow, (command, code, result[-1500:])
        # The offline guest also logs DNS failures from the time service.
        for line in result.splitlines():
            if line != b"ntpd: failed to resolve pool.ntp.org":
                assert b"mkdir" not in line and b"failed to" not in line, line
        return result

    def question(self):
        """The desktop itself draws the question, so only the picture shows it."""
        picture = self.guest.log.with_name("question.ppm")
        for _ in range(90):
            self.guest.send(f'screendump "{picture}"')
            header, _, pixels = picture.read_bytes().partition(b"\n255\n")
            width = int(header.split()[1])
            at = (BUTTON[1] * width + BUTTON[0]) * 3
            if pixels[at:at + 3] == BLUE:
                time.sleep(1)  # It ignores answers while it still opens.
                self.guest.screenshot("question")
                return
            time.sleep(1)
        raise TimeoutError("no question about the permission")

    def shows(self, path, text):
        result = self.guest.command(f"/System/bin/cat {ROOTFS}/{path}")
        assert text.encode() in result, (path, result[-400:])

    def inspect_path(self, tool, target, status):
        # Retry only when a duplicated key made the guest inspect a different path.
        for _ in range(3):
            result = self.guest.command(f"/System/bin/{tool} {target}", expected_status=status)
            other = re.search(rb"cannot (?:stat|access) '([^']*)'", result)
            if not other or other[1] == target.encode():
                return result
        raise AssertionError((target, result[-400:]))

    def missing(self, path):
        target = f"{ROOTFS}/{path}"
        result = self.inspect_path("ls", target, 2)
        assert f"'{target}': No such file or directory".encode() in result, result[-400:]

    def remove(self, name, sibling):
        """Check both decisions and keep the other package in the shared folder."""
        command = f"lxe apt remove -y {name}"
        path = f"opt/lxeprobe/{name}"
        self.shows(path, f"{name} 1")
        if self.uid != ADMIN:
            refused = self.lxe(command, allow=False)
            assert b"Administrator approval was denied or expired." in refused, refused[-400:]
            self.shows(path, f"{name} 1")
        self.lxe(command)
        self.missing(path)
        self.missing(f"usr/share/lxeprobe/{name}")
        self.shows(f"opt/lxeprobe/{sibling}", f"{sibling} 1")

    def refused(self, name):
        """No other program of the account gets the right of LXE."""
        shared = f"{ROOTFS}/usr/share/lxeprobe"
        for command in (f"cp /System/bin/ls {shared}/new", f"mkdir {shared}/new", f"rm {shared}/{name}",
                        f"mv {shared}/{name} {shared}/new", f"chmod 666 {shared}/{name}",
                        f"chown {self.uid} {shared}/{name}"):
            self.guest.offset = self.guest.log.stat().st_size
            self.guest.enter("/System/bin/" + command)
            self.guest.wait(self.guest.done.replace(b"code=0 ", rb"code=\d+ "), 30)
        self.shows(f"usr/share/lxeprobe/{name}", name)
        self.missing("usr/share/lxeprobe/new")
        # Nobody prepares the folder of a service that is installed later.
        for folder in CLOSED:
            self.guest.offset = self.guest.log.stat().st_size
            self.guest.enter(f"/System/bin/mkdir {ROOTFS}/{folder}/new")
            self.guest.wait(self.guest.done.replace(b"code=0 ", rb"code=\d+ "), 30)
            self.missing(f"{folder}/new")

    def stat(self, path):
        return self.inspect_path("stat", f"{ROOTFS}/{path}", 0)

    def owners(self, names):
        """Everything belongs to root and has the mode of its package."""
        paths = [*SHARED, *(entry for name in names for entry in files(name))]
        for path, mode in paths:
            result = self.stat(path)
            assert re.search(rb"Uid: 0 +Gid: 0\b", result), (path, result[-400:])
            stored = int(re.search(rb"Mode: 0x([0-9A-F]+)", result)[1], 16)
            assert (stored & 0xFFF) == native(mode, path in dict(SHARED)), (path, hex(stored), oct(mode))
        for path in CLOSED:
            stored = int(re.search(rb"Mode: 0x([0-9A-F]+)", self.stat(path))[1], 16)
            assert (stored & 0xFFF) == native(0o755, True), (path, hex(stored))
        for name in names:
            result = self.stat(f"run/{name}")
            assert re.search(rb"Uid: [1-9]\d\d +Gid: [1-9]\d\d\b", result), (name, result[-400:])
        result = self.stat("etc/ld.so.cache")
        assert re.search(rb"Uid: 0 +Gid: 0\b", result), result[-400:]


def native(mode, folder):
    """The access bits of libs/stdlib/src/posix.rs."""
    bits = 0
    for shift in (6, 3, 0):
        rwx = mode >> shift & 7
        bits = bits << 4 | (rwx >> 2 & 1) | (rwx >> 1 & 1) * 2 | (8 if folder and rwx & 3 == 3 else 0)
    return bits


def main():
    options = parser()
    args = options.parse_args()
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    args.nvme = True
    base = (ROOT / "current").resolve(strict=True)
    names = ["probea", "probeb", "probec"]
    packages = [package(args.root, name, 1) for name in names]
    newer, _ = package(args.root, names[0], 2)
    program, index = sign(args.root, (args.build / "sysroot/System/bin/lxe").resolve(strict=True),
                          "".join(text for _, text in packages))
    kernel = args.kernel and args.kernel.resolve(strict=True)
    changed = [(program, "/System/bin/lxe"),
               ((args.build / "sysroot/System/bin/lxed").resolve(strict=True), "/System/bin/lxed"), *index, (newer, "/newer.deb"),
               *((archive, f"{CACHE}/{name}_1_{name}.deb") for name, (archive, _) in zip(names, packages))]
    if kernel:
        changed.append((kernel, "/System/kernel.bin"))

    for order in ([ADMIN, FIRST, SECOND], [FIRST, ADMIN, SECOND], [FIRST, SECOND, ADMIN]):
        label = "-".join(map(str, order))
        disk = args.root / f"{label}.qcow2"
        overlay(base, disk, changed)
        if kernel:
            inject_esp_kernel(base / "anyos-uefi.img", disk, kernel)
        machine = Machine(args, disk)

        def install(work, name):
            work.lxe(f"lxe apt install -y {name}")
            work.shows(f"usr/share/lxeprobe/{name}.link", f"{name} 1")

        def last(work):
            install(work, names[2])
            # Replace what somebody else has installed, and remove it.
            work.lxe("lxe pkg install /newer.deb")
            work.shows(f"usr/share/lxeprobe/{names[0]}", f"{names[0]} 2")
            work.remove(names[1], names[2])

        def second(work):
            if work.uid != ADMIN:
                work.lxe(f"lxe apt install -y {names[1]}", allow=False)
                work.refused(names[0])
            install(work, names[1])
            if work.uid != ADMIN:
                work.refused(names[1])

        machine.use(order[0], lambda work: install(work, names[0]))
        machine.use(order[1], second)
        machine.use(order[2], last)
        machine.use(ADMIN, lambda work: work.owners([names[0], names[2]]))
        disk.unlink()
        print("PASS accounts", " then ".join(map(str, order)), flush=True)


if __name__ == "__main__":
    main()
