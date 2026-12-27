#!/usr/bin/env python3
"""Linux programs with windows have a sound server, also when the files of LXE
lack the permission to execute them. The installer of anyOS copies them so:
without it, no program had sound over PulseAudio or a symbol in the menu bar.
--launcher and --session put freshly built files into the shared image."""
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check

GUEST = "/System/var/lxe/rootfs"
HELPERS = " ".join(f"/usr/local/bin/{name}" for name in ("lxe-tray-session", "lxe-tray", "lxe-sound"))
SCRIPT = """#!/bin/sh
server="${PULSE_SERVER#unix:}"
[ -S "$server" ] && echo "sound server" > "$HOME/sound-$1" || echo "none: $PULSE_SERVER" > "$HOME/sound-$1"
"""


def main():
    cli = parser()
    cli.add_argument("--launcher", type=Path)
    cli.add_argument("--session", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    script = args.output / "sound.sh"
    script.write_text(SCRIPT)
    script.chmod(0o755)
    changed = [(script, f"{GUEST}/opt/sound.sh")]
    for file, name in ((args.launcher, "lxe-user"), (args.session, "lxe-tray-session")):
        if file:
            changed.append((file.resolve(strict=True), f"{GUEST}/usr/local/bin/{name}"))
    disk = args.output / "test.qcow2"
    overlay((ROOT / "current").resolve(strict=True), disk, changed)
    wrong = []
    with boot(args, disk, fresh=True) as guest:
        guest.open_terminal()
        for mode in ("0755", "0644"):
            guest.command(f"lxe run /bin/chmod {mode} {HELPERS}")
            guest.command(f"lxe gui --user /opt/sound.sh {mode}")
            out = guest.command(f"lxe run --user /bin/cat /home/lxe-0/sound-{mode}")
            right = b"\nsound server" in out.replace(b"\r", b"")
            print("PASS" if right else "FAIL", "sound server with mode", mode, flush=True)
            if not right:
                wrong.append(mode)
    check(not wrong, f"no sound server with mode {wrong}")
    print("PASS the helpers of LXE start", flush=True)


if __name__ == "__main__":
    main()
