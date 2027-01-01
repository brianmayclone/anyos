#!/usr/bin/env python3
"""After an update, Linux programs with windows have the sound server and the
other helpers of the new version. An update leaves /System/var alone, and the
installer copies files without the permission to execute them. So the helpers
of the shared image stay in place here without that permission, and only lxed,
lxe and /System/share/lxe/helpers come from the build."""
import hashlib
import re

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check

GUEST = "/System/var/lxe/rootfs"
SHARED = "/System/share/lxe/helpers"
PROGRAMS = ("lxe-user", "lxe-tray-session", "lxe-tray", "lxe-sound", "lxe-secrets")
SCRIPT = """#!/bin/sh
server="${PULSE_SERVER#unix:}"
[ -S "$server" ] && echo "sound server" > "$HOME/sound" || echo "none: $PULSE_SERVER" > "$HOME/sound"
"""


def main():
    cli = parser()
    cli.add_argument("--old", action="store_true", help="change nothing, to see the fault")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    script = args.output / "sound.sh"
    script.write_text(SCRIPT)
    script.chmod(0o755)
    sysroot = args.build.resolve(strict=True) / "sysroot"
    changed = [(script, f"{GUEST}/opt/sound.sh")]
    if not args.old:
        changed += [(sysroot / f"System/bin/{name}", f"/System/bin/{name}") for name in ("lxe", "lxed")]
        changed += [(file, f"{SHARED}/{file.name}") for file in sorted((sysroot / SHARED[1:]).iterdir())]
    disk = args.output / "test.qcow2"
    overlay((ROOT / "current").resolve(strict=True), disk, changed)
    # Two starts: the first takes away the permission, the second is the test.
    with boot(args, disk, fresh=True, online=True) as guest:
        guest.open_terminal()
        # Programs without D-Bus have sound as well.
        guest.command("lxe apt install -y libxcb1", timeout=300)
        guest.command("/System/bin/svc restart lxed")
        guest.command("lxe gui --user /opt/sound.sh")
        alone = guest.command("lxe run --user /bin/cat /home/lxe-0/sound").replace(b"\r", b"")
        guest.command("lxe apt install -y dbus-daemon libxcb1 libsystemd0", timeout=300)
        guest.command("lxe run /bin/chmod 0644 " + " ".join(f"/usr/local/bin/{name}" for name in PROGRAMS))
        guest.command("/System/bin/svc restart lxed")
        guest.command("lxe run /bin/true")
        guest.command("lxe gui --user /opt/sound.sh")
        sound = guest.command("lxe run --user /bin/cat /home/lxe-0/sound").replace(b"\r", b"")
        sums = guest.command("lxe run /usr/bin/sha256sum " + " ".join(f"/usr/local/bin/{name}" for name in PROGRAMS))
        modes = guest.command("lxe run /usr/bin/stat -c %a:%n " + " ".join(f"/usr/local/bin/{name}" for name in PROGRAMS))
    wrong = []
    for name in PROGRAMS:
        want = hashlib.sha256((sysroot / f"{SHARED[1:]}/{name}").read_bytes()).hexdigest().encode()
        if not re.search(want + rb"\s+/usr/local/bin/" + name.encode() + rb"\s", sums):
            wrong.append(f"{name} is the old one")
        if b"755:/usr/local/bin/" + name.encode() + b"\r" not in modes and b"755:/usr/local/bin/" + name.encode() + b"\n" not in modes:
            wrong.append(f"{name} may not be executed")
    if b"\nsound server" not in sound:
        wrong.append("no sound server")
    if b"\nsound server" not in alone:
        wrong.append("no sound server without D-Bus")
    check(not wrong, "; ".join(wrong))
    print("PASS the helpers of LXE are new after an update, and programs have a sound server", flush=True)


if __name__ == "__main__":
    main()
