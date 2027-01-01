#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compare the stock and candidate MSIX dialogs using the same offline verifier.

Pass a candidate anyOS wxe binary and a new output directory. Inspect the
screenshots in pairs. Only the unreadable signature warning should change.
No package is installed. This exercises the absolute path entry used by Finder.
"""
import argparse
import hashlib
from pathlib import Path
import re
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot
from run import check
from test_msix_install import archive, block_map, close, manifest


def fixture(signature):
    files = [("AppxManifest.xml", manifest())]
    files += [("AppxBlockMap.xml", block_map(files)), ("[Content_Types].xml", b"<Types/>")]
    if signature:
        # An invalid prefix fails before any attempt to refresh trust data.
        files.append(("AppxSignature.p7x", b"unreadable"))
    records, central = archive(files)
    return records + close(records, central)


def capture(guest, command, name, status):
    guest.enter(f"{command} /system/bin/{name}.msix")
    pattern = rb"wxe spawn: '[^']*/appxdeploy\.exe' -> T([1-9]\d*) \(pe32\+,"
    started = guest.wait(pattern, 30)
    dialogs = re.findall(rb"compositor: create_window tid=(\d+) win=\d+ size=480x300\b", started)
    check(len(dialogs) == 1, "expected one package dialog")
    pid = re.search(pattern, started)[1]
    result = rb"lxe exit: tid=" + pid + rb" parent=(\d+) code=(\d+) "
    data = guest.wait(result, 30)
    parent, actual = re.search(result, data).groups()
    check(int(actual) == status, f"{name} verifier returned {int(actual):#x}")
    launcher = rb"lxe exit: tid=" + parent + rb" parent=" + dialogs[0] + rb" code=(\d+) "
    check(int(re.search(launcher, guest.wait(launcher, 30))[1]) == status, "unexpected launcher result")
    guest.screenshot(f"{command}-{name}")
    guest.key("alt-f4")
    closed = guest.wait(guest.done, 30)
    check(b"lxe exit: tid=" + dialogs[0] + b" " in closed, "unexpected dialog exit")
    print(f"{command} {name} {status:#x}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    base = (ROOT / "clean").resolve()
    for binary in (base / "sysroot/System/bin/wxe", args.candidate):
        print(binary.name, hashlib.sha256(binary.read_bytes()).hexdigest())
    cases = {"unreadable": 0x8009200D, "unsigned": 0x800B0100}
    files = [(args.candidate, "/System/bin/wxecheck")]
    for name in cases:
        package = args.output / f"{name}.msix"
        package.write_bytes(fixture(name == "unreadable"))
        files.append((package, "/System/bin/" + package.name))
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        disk = Path(tmp) / "guest.qcow2"
        overlay(base, disk, files)
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.command("wxe setup", expected_status=0)
            for name, status in cases.items():
                for command in ("wxe", "wxecheck"):
                    capture(guest, command, name, status)
    print("Verifier and launcher results matched. Inspect the four dialog captures.")


if __name__ == "__main__":
    main()
