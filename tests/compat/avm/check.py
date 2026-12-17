#!/usr/bin/env python3
"""Boot a disposable anyOS snapshot with the fixtures from fixtures.sh."""
import argparse
from pathlib import Path
import sys
import time

sys.path.insert(0,str(Path(__file__).resolve().parents[2]))
from compat.desktop import options, desktop


def expect(guest, marker):
    result = guest.wait(marker + rb"|AVM ERROR|AVM DISK FAILURE|VM stopped", 120)
    if not result.endswith(marker):
        raise AssertionError(result[-800:])
    print(marker.decode(), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/avm-smoke")
    parser.add_argument("--linux", action="store_true", help="also use the direct Linux fixture")
    parser.add_argument("--locks", action="store_true", help="use fixtures built with AVM_LOCK_TEST=1")
    args = parser.parse_args()
    args.output = Path(args.output)
    with desktop(args, snapshot=True, network=False) as (guest, _):
        guest.delay = .09
        for cmd, marker in [
            ("avm test", b"AVM TEST PASS"),
            ("avm boot --config /iso.vm", b"AVM INSTALL PASS"),
            ("avm boot --config /disk.vm", b"AVM DISK PASS"),
        ]:
            guest.enter(cmd)
            expect(guest, marker)
            guest.wait(rb"\[avm\] destroy_vm [^\n]*result=ok", 20)
            if marker == b"AVM INSTALL PASS":
                expect(guest, b"AVM RESTART")
                expect(guest, b"AVM DISK PASS")
                guest.wait(rb"\[avm\] destroy_vm [^\n]*result=ok", 20)
            time.sleep(.5)
        if args.locks:
            guest.enter("/avmlock")
            result = guest.wait(rb"AVM LOCK (?:PASS|FAIL)", 30)
            if b"AVM LOCK PASS" not in result:
                raise AssertionError(result[-800:])
            print("AVM LOCK PASS", flush=True)
            time.sleep(.5)
        if args.linux:
            guest.enter("avm boot --config /linux.vm")
            expect(guest, b"AVM LINUX PASS")
            log = guest.log.read_bytes()
            if b"Total of 2 processors activated" not in log:
                raise AssertionError("Linux did not report both virtual processors")
            print("AVM LINUX SMP PASS")
            # Some small test kernels omit the built-in AT keyboard driver.
            # When present, it must initialize without delayed replies.
            for line in log.splitlines():
                if b"atkbd serio" in line and (
                    b"Failed to enable keyboard" in line or b"Spurious ACK" in line
                ):
                    raise AssertionError(line)
            if b"/devices/platform/i8042/serio0/input/" in log:
                print("AVM LINUX KEYBOARD PASS")


if __name__ == "__main__":
    main()
