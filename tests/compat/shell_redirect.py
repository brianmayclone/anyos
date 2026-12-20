"""Verify redirected arguments and file contents in the graphical terminal."""
from common_base import ROOT, overlay
from linux_gui import boot, parser


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    terminal = "Applications/Terminal.app/Terminal"
    fixture = args.output / "binary"
    fixture.write_bytes(bytes.fromhex("ff0081fe"))
    overlay((ROOT / "current").resolve(strict=True), disk,
            [(fixture, "/binary"), (args.build / "sysroot" / terminal, "/" + terminal)])
    with boot(args, disk, fresh=True, online=False) as guest:
        guest.command("/System/bin/echo ok >> /binary")
        dump = guest.command("/System/bin/xxd /binary")
        assert b"00000000: ff00 81fe 6f6b 0d0a " in dump, dump[-450:]
        print("PASS binary prefix retained")
        for command, path, expected in [
            ("preserved > /existing", "/existing", [b"preserved"]),
            ("next >>   /existing", "/existing", [b"preserved", b"next"]),
            ("first > /other last", "/other", [b"first last"]),
            ("compact>/existing", "/existing", [b"compact"]),
        ]:
            guest.command("/System/bin/echo " + command)
            output = guest.command("/System/bin/cat " + path)
            # The serial cursor starts partway through the previous exit record.
            lines = output.splitlines()[1:]
            lines = [line for line in lines if line and not line.startswith(
                (b"[", b"GPU-STATS:", b"MGMT-STATS:"))]
            assert lines == expected, (command, lines)
            print("PASS", command)


if __name__ == "__main__":
    main()
