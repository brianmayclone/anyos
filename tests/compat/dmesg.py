"""Check short help and a full kernel log through pipes and redirected files."""
import re
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check


def output(guest, command, reader):
    # Either pipeline process can exit first. Read both from the same boundary.
    boundary = guest.log.stat().st_size
    guest.offset = boundary
    guest.command(command, timeout=30)
    for program in ([b"dmesg", reader] if " | " in command else [reader]):
        guest.offset = boundary
        start = guest.wait(rb"spawn: '/System/bin/" + program + rb"' -> T\d+ ", 30)
        tid = re.search(rb"-> T(\d+) $", start)[1]
        guest.offset = boundary
        result = guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=\d+ ", 30)
        check(result.endswith(b" code=0 "), f"{command}: {result[-160:]}")


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    program = args.build / "sysroot/System/bin/dmesg"
    overlay(args.base, disk, [(program, "/System/bin/dmesg")])
    with boot(args, disk, fresh=True) as guest:
        guest.command("/System/bin/echo latekernelmarker")
        for command, size, marker in [
            ("dmesg --help", len(b"dmesg - Print kernel messages\n\nUsage: dmesg\n"), "Usage"),
            ("dmesg", 32768, "latekernelmarker"),
        ]:
            output(guest, command + " > logcopy", b"dmesg")
            for source in [command + " | ", ""]:
                file = "" if source else " logcopy"
                # The desktop shell does not mirror the last pipe to serial.
                output(guest, source + "wc -c" + file + " > bytecount", b"wc")
                output(guest, f"grep -qw {size} bytecount", b"grep")
                output(guest, source + "grep -q " + marker + file, b"grep")
                print("PASS", command, "pipe" if source else "file", size, marker)


if __name__ == "__main__":
    main()
