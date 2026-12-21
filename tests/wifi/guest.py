#!/usr/bin/env python3
"""Boot anyOS in a networkless UEFI guest and run the actual station binary."""
import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/wifi")
    with desktop(parser.parse_args()) as (guest, _):
        # This guest has no radio. Consume its status before the next command.
        guest.command("wifi status", 20, expected_status=1)
        out = guest.command("wifi selftest", 20)
        guest.screenshot("protocols")
        if any(b"PASS " + case not in out for case in
               b"wpa_tkip wpa_ccmp ccmp derived pmf psk256 sae h2e".split()):
            raise RuntimeError("guest station result missing")
        print("GUEST_WIFI_OK")


if __name__ == "__main__":
    main()
