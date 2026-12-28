#!/usr/bin/env python3
"""Linux programs keep secrets in the anyOS keyring, each its own.

Needs the network for libsecret-tools. --replace puts newly built files into
the disposable disk.
"""
import shutil

from linux_gui import HERE, boot, check, parser, stage


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--replace", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"))
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    args.persistent_overlay = True

    def prepare(root, opt):
        shutil.copy(HERE / "linux_secrets_guest.sh", opt / "secrets.sh")
        for host, guest in args.replace:
            target = root / guest.lstrip("/")
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(host, target)

    disk = stage(args, prepare)

    def run(guest, shell, step):
        out = guest.command(f"lxe gui --user {shell} /opt/secrets.sh {step}", 120)
        check(b"LXE_SECRETS_OK " + step.encode() in out, f"{step} failed")
        print("PASS", step, flush=True)

    with boot(args, disk, install=True) as guest:
        # Every graphical program brings libxcb1; secret-tool alone does not.
        guest.command("lxe apt install -y libxcb1 libsecret-tools dbus-daemon dbus-bin dbus-session-bus-common", 600)
        run(guest, "/bin/sh", "write")
        run(guest, "/bin/dash", "independent")
        guest.command("sync")
    # The keyring outlives the program, its bus and the system.
    with boot(args, disk) as guest:
        run(guest, "/bin/sh", "read")
        run(guest, "/bin/dash", "independent_read")


if __name__ == "__main__":
    main()
