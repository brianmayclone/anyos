#!/usr/bin/env python3
"""Write sysroot/System/timezones.tsv from the time zone database of the host.

Columns: IANA name, current rule in POSIX notation, countries. The database
(https://www.iana.org/time-zones) is in the public domain.
"""
import pathlib

SOURCE = pathlib.Path("/usr/share/zoneinfo")
TARGET = pathlib.Path(__file__).resolve().parent.parent / "sysroot/System/timezones.tsv"


def rule(name):
    data = (SOURCE / name).read_bytes()
    if data[:4] != b"TZif" or data[-1:] != b"\n":
        raise SystemExit(f"{name}: not a time zone file of version 2 or later")
    return data[:-1].rsplit(b"\n", 1)[1].decode("ascii")


rows = {}
for line in (SOURCE / "zone.tab").read_text("utf-8").splitlines():
    if line and not line.startswith("#"):
        countries, _, name = line.split("\t")[:3]
        rows[name] = f"{name}\t{rule(name)}\t{countries}"
TARGET.write_text("UTC\tUTC0\t\n" + "".join(rows[name] + "\n" for name in sorted(rows)), "utf-8")
print(len(rows) + 1, "zones")
