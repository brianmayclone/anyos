#!/usr/bin/env python3
"""Programs can neither change their code nor run their data.

usage: program_protection.py DISK OUTPUT
"""
import sys
import types
from pathlib import Path

import linux_gui


def main():
    disk, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    args = types.SimpleNamespace(output=out, qemu="/usr/bin/qemu-system-x86_64", ovmf="/usr/share/qemu/OVMF.fd",
                                 host_gpu=None)
    with linux_gui.boot(args, disk, fresh=True) as guest:
        guest.command("kstress --protection")
    print("PASS protection of programs")


if __name__ == "__main__":
    main()
