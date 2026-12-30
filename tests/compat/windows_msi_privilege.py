# SPDX-License-Identifier: MIT
"""Build or verify the two-account MSI worker probe (#2010)."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess

from run import check
from windows_msi_filter import measure


def build(out):
    script = Path(__file__).with_name("build-pe-msi-action.sh")
    subprocess.run(["bash", script, out, "x86", "--scheduled-launch"], check=True)
    for name in ("plain.msi", "gate.msi"):
        shutil.copyfile(out / "CancelAction.msi", out / name)
    table = out / "LaunchCondition.idt"
    table.write_bytes(b"Condition\tDescription\r\ns255\tl255\r\nLaunchCondition\tCondition\r\n"
                      b"Privileged\tRequires Privileged\r\n")
    subprocess.run(["msibuild", "gate.msi", "-i", table.name], check=True, cwd=out)


def check_helpers(trace, parent, expected):
    # The fixture contains two x86 actions. Each needs its own host only
    # when the x64 installer gets past LaunchConditions.
    hosts = list(re.finditer(rb"wxe spawn: '[^']+/Host\.exe' -> T(\d+) \(([^,]+),", trace, re.I))
    check(len(hosts) == expected and len({m[1] for m in hosts}) == expected,
          "unexpected action host count")
    for host in hosts:
        exits = list(re.finditer(rb"lxe exit: tid=" + host[1] + rb" parent=(\d+) code=(\d+) ", trace))
        check(host[2] == b"pe32" and len(exits) == 1 and exits[0][1] == parent
              and exits[0][2] == b"0" and host.end() < exits[0].start(), "wrong action host or exit")


def verify(data, uid, *, x64=False):
    folder, abi = (b"system32", b"pe32+") if x64 else (b"syswow64", b"pe32")
    auth = list(re.finditer(rb"compositor: authentication complete, uid=(\d+)\b", data))
    check(len(auth) == 1 and int(auth[0][1]) == uid, "wrong or ambiguous login")
    starts = list(re.finditer(rb"\[\d+\] wxe spawn: '[^']+/msiexec\.exe' -> T(\d+) ", data))
    check(len(starts) == 2 and starts[0].start() > auth[0].end(), "expected two installer runs")
    for start, limit, name in zip(starts, (starts[1].start(), len(data)), (b"plain", b"gate")):
        block = data[start.start():limit]
        check(b"/windows/" + folder + b"/msiexec.exe'" in start[0].lower()
              and block[len(start[0]):].startswith(b"(" + abi + b","), "wrong MSI engine")
        blocked = uid == 1000 and name == b"gate"
        status = 1603 if blocked else 1602
        measure(block, status)
        ends = list(re.finditer(rb"wxe run: process " + start[1] + rb" exited with (\d+)\b", block))
        check(len(ends) == 1 and int(ends[0][1]) == status, "unexpected launcher result")
        trace = block[:ends[0].start()]
        check_helpers(trace, start[1], 2 if x64 and not blocked else 0)
        opened = re.findall(rb"wxe file: open '([^'\r\n]+\.msi)' error 0\b", trace, re.I)
        check(set(opened) == {b"c:/" + name + b".msi"}, "wrong or missing test package")
        refusal = b"[wxe-msi] the package refuses to install in this state"
        cancel = b"[wxe-msi] action Verify failed: 1602"
        check(trace.splitlines().count(refusal) == int(blocked) and trace.splitlines().count(cancel) == int(not blocked),
              "expected either worker refusal or DLL cancellation")
        print(uid, name.decode(), status)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    mode = cli.add_mutually_exclusive_group(required=True)
    mode.add_argument("--build", type=Path, metavar="OUT")
    mode.add_argument("--check", type=Path, nargs=2, metavar=("STANDARD_LOG", "ROOT_LOG"))
    mode.add_argument("--check-x64", type=Path, nargs=2, metavar=("STANDARD_LOG", "ROOT_LOG"))
    args = cli.parse_args()
    if args.build:
        build(args.build)
    else:
        for path, uid in zip(args.check or args.check_x64, (1000, 0)):
            verify(path.read_bytes(), uid, x64=args.check_x64 is not None)
