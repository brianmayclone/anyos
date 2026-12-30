# SPDX-License-Identifier: MIT
"""Build or verify the two-account MSI worker probe (#2010)."""
import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess

from run import check
from windows_msi_filter import DRIVE, measure


def add_version_check(out):
    source = out / "versions"
    script = Path(__file__).with_name("build-msi-property-compare.sh")
    subprocess.run(["bash", script, source, "--registry"], check=True)
    for package, version in (("plain", "pass"), ("gate", "pass"), ("high", "block")):
        target = out / (package + ".msi")
        if package == "high":
            shutil.copyfile(out / "CancelAction.msi", target)
        reference = source / (version + ".msi")

        def export(path, table):
            return subprocess.check_output(["msiinfo", "export", path, table])

        sequence = export(target, "InstallExecuteSequence")
        properties = export(target, "Property")
        launch = export(reference, "LaunchCondition")
        if package != "plain":
            launch += b"Privileged\tRequires Privileged\r\n"
        minimum, = (row for row in export(reference, "Property").splitlines()
                    if row.startswith(b"MinVersion\t"))
        tables = {
            "RegLocator": export(reference, "RegLocator"),
            "AppSearch": export(reference, "AppSearch"),
            "InstallExecuteSequence": sequence + b"AppSearch\t\t25\r\n",
            "Property": properties + minimum + b"\r\n",
            "LaunchCondition": launch,
        }
        command = ["msibuild", target.name]
        for name, data in tables.items():
            path = out / (name + ".idt")
            path.write_bytes(data)
            command.extend(["-i", path.name])
        subprocess.run(command, cwd=out, check=True)


def build(out, *, registry=False):
    script = Path(__file__).with_name("build-pe-msi-action.sh")
    subprocess.run(["bash", script, out, "x86", "--scheduled-launch"], check=True)
    for name in ("plain.msi", "gate.msi"):
        shutil.copyfile(out / "CancelAction.msi", out / name)
    if registry:
        add_version_check(out)
        return
    table = out / "LaunchCondition.idt"
    table.write_bytes(b"Condition\tDescription\r\ns255\tl255\r\nLaunchCondition\tCondition\r\n"
                      b"Privileged\tRequires Privileged\r\n")
    subprocess.run(["msibuild", "gate.msi", "-i", table.name], check=True, cwd=out)


def check_helpers(trace, parent, expected):
    # The fixture contains two x86 actions. Each needs its own host only
    # when the x64 installer gets past LaunchConditions.
    # The launcher can report before the kernel prints the installer exit.
    # Count conflicting records even after the first of those two reports.
    end = re.search(rb"lxe exit: tid=" + parent + rb" parent=|wxe run: process " + parent + rb" exited with ", trace)
    check(end is not None, "missing installer end")
    hosts = list(re.finditer(rb"wxe spawn: '[^']+/Host\.exe' -> T(\d+) \(([^,]+),", trace, re.I))
    check(len(hosts) == expected and len({m[1] for m in hosts}) == expected,
          "unexpected action host count")
    for host in hosts:
        exits = list(re.finditer(rb"lxe exit: tid=" + host[1] + rb" parent=(\d+) code=(-?\d+) ", trace))
        check(host[2] == b"pe32" and len(exits) == 1 and exits[0][1] == parent
              and exits[0][2] == b"0" and host.end() <= exits[0].start() < end.start(),
              "wrong action host or exit")


def verify(data, uid, *, x64=False, registry=False):
    folder, abi = (b"system32", b"pe32+") if x64 else (b"syswow64", b"pe32")
    auth = list(re.finditer(rb"compositor: authentication complete, uid=(\d+)\b", data))
    check(len(auth) == 1 and int(auth[0][1]) == uid, "wrong or ambiguous login")
    starts = list(re.finditer(rb"\[\d+\] wxe spawn: '[^']+/msiexec\.exe' -> T(\d+) ", data))
    names = (b"plain", b"gate", b"high") if registry else (b"plain", b"gate")
    check(len(starts) == len(names) and starts[0].start() > auth[0].end(), "unexpected installer runs")
    limits = [s.start() for s in starts[1:]] + [len(data)]
    for start, limit, name in zip(starts, limits, names):
        block = data[start.start():limit]
        check(b"/windows/" + folder + b"/msiexec.exe'" in start[0].lower()
              and block[len(start[0]):].startswith(b"(" + abi + b","), "wrong MSI engine")
        blocked = name == b"high" or (uid == 1000 and name == b"gate")
        status = 1603 if blocked else 1602
        # A live AppSearch before the DLLs starts a second WXE process.
        measure(block, status, worker_count=2 if registry and not blocked else 1)
        ends = list(re.finditer(rb"wxe run: process " + start[1] + rb" exited with (\d+)\b", block))
        check(len(ends) == 1 and int(ends[0][1]) == status, "unexpected launcher result")
        trace = block[:ends[0].start()]
        check_helpers(block, start[1], 2 if x64 and not blocked else 0)
        opened = re.findall(rb"wxe file: open '([^'\r\n]+\.msi)' error 0\b", trace, re.I)
        check(set(opened) == {b"c:/" + name + b".msi"}, "wrong or missing test package")
        refusal = b"[wxe-msi] the package refuses to install in this state"
        cancel = b"[wxe-msi] action Verify failed: 1602"
        check(trace.splitlines().count(refusal) == int(blocked) and trace.splitlines().count(cancel) == int(not blocked),
              "expected either worker refusal or DLL cancellation")
        print(uid, name.decode(), status)


def compare_runs(paths):
    remaining = {(uid, engine) for uid in (0, 1000) for engine in ("syswow64", "system32")}
    required = {DRIVE + name for name in ("plain.msi", "gate.msi", "high.msi")}
    reference = None
    for path in paths:
        record = json.loads((path / "inputs.json").read_text())
        uid, engine = record["uid"], record["engine"]
        check(type(uid) is int and (uid, engine) in remaining, f"{path}: unexpected or repeated account/engine")
        remaining.remove((uid, engine))
        inputs = record["inputs"]
        check(isinstance(inputs, dict) and required <= inputs.keys(), f"{path}: incomplete package list")
        check(re.fullmatch(r"[0-9a-f]{40}", record["base"]) and
              all(re.fullmatch(r"[0-9a-f]{64}", digest) for digest in (record["disk"], *inputs.values())),
              f"{path}: invalid input digest")
        identity = record["base"], record["disk"], inputs
        if reference is None:
            reference = identity
        check(identity == reference, f"{path}: baseline or injected files differ")
        verify((path / "verify.log").read_bytes(), uid, registry=True, x64=engine == "system32")
    check(not remaining, "incomplete account and engine coverage")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--registry", action="store_true", help="include the version search and high minimum control")
    mode = cli.add_mutually_exclusive_group(required=True)
    mode.add_argument("--build", type=Path, metavar="OUT")
    mode.add_argument("--check", type=Path, nargs=2, metavar=("STANDARD_LOG", "ROOT_LOG"))
    mode.add_argument("--check-x64", type=Path, nargs=2, metavar=("STANDARD_LOG", "ROOT_LOG"))
    mode.add_argument("--compare", type=Path, nargs=4, metavar="RUN", help="check four registry guest directories")
    args = cli.parse_args()
    if args.compare:
        compare_runs(args.compare)
    elif args.build:
        build(args.build, registry=args.registry)
    else:
        for path, uid in zip(args.check or args.check_x64, (1000, 0)):
            verify(path.read_bytes(), uid, x64=args.check_x64 is not None, registry=args.registry)
