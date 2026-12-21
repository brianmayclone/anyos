"""Isolate Qt teardown from Kdenlive rendering on a fresh shared LXE image.

Build tests/compat/linux_qt_shutdown.cpp with Debian Bookworm Qt headers.
Run python3 tests/compat/lxe_qt_shutdown.py ./qexit --output build/qt-exit
A Linux control run uses dbus-run-session -- xvfb-run -a ./qexit worker.
"""

from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check

MODES = ("widget", "bus", "network", "gl", "glshare", "quick", "quickshare",
         "quicknet", "worker")


def main():
    cli = parser()
    cli.add_argument("binary", type=Path)
    args = cli.parse_args()
    if args.image or args.kernel:
        cli.error("requires an unmodified shared LXE image")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    overlay((ROOT / "current").resolve(strict=True), disk,
            [(args.binary.resolve(strict=True), "/System/var/lxe/rootfs/opt/qexit")])
    with boot(args, disk, install=True, fresh=True) as guest:
        guest.command("lxe apt install -y libqt5quickwidgets5 libqt5widgets5 "
                      "libqt5network5 libqt5dbus5 dbus-daemon dbus-bin "
                      "dbus-session-bus-common libgl1-mesa-dri", 900)
        for mode in MODES:
            log = guest.command("lxe gui --user /opt/qexit " + mode, 40)
            stages = [b"event loop ended", b"widgets destroyed",
                      b"leaving application scope", b"application destroyed"]
            if mode == "worker":
                stages.insert(0, b"offscreen ready")
            for stage in stages:
                _, found, log = log.partition(b"QTEXIT " + stage)
                check(found, f"{mode} did not reach {stage!r}")
            print(f"PASS {mode}", flush=True)


if __name__ == "__main__":
    main()
