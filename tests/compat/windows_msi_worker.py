# SPDX-License-Identifier: MIT
"""Run the MSI privilege and AppSearch fixtures in one fresh technical guest."""
import hashlib
import json
from pathlib import Path
import tempfile

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check
from windows_msi_filter import DRIVE
from windows_msi_privilege import verify


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--packages", required=True, type=Path, help="directory built with --registry --build")
    cli.add_argument("--wxe", type=Path)
    cli.add_argument("--root", action="store_true", help="use technical root instead of UID 1000")
    cli.add_argument("--x64", action="store_true", help="run System32 instead of SysWOW64")
    args = cli.parse_args()
    if args.image:
        cli.error("use --base with a published baseline directory")
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "lxe", "use the two-account LXE baseline")
    uid = 0 if args.root else 1000
    engine = "system32" if args.x64 else "syswow64"
    packages = ("plain.msi", "gate.msi", "high.msi")
    changes = [(args.packages / name, DRIVE + name) for name in packages]
    if args.wxe:
        changes.append((args.wxe, "/System/bin/wxe"))
    if args.kernel:
        changes.append((args.kernel, "/System/kernel.bin"))
    inputs = {dest: hashlib.sha256(path.read_bytes()).hexdigest() for path, dest in changes}
    record = dict(base=meta["commit"], disk=meta["sha256"], uid=uid, engine=engine, inputs=inputs)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    (args.output / "inputs.json").write_text(json.dumps(record, indent=2) + "\n")
    print(meta["commit"], uid, engine, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        disk = Path(tmp) / "guest.qcow2"
        overlay(base, disk, changes)
        if args.kernel:
            inject_esp_kernel(base / DISK, disk, args.kernel)
        with boot(args, disk, fresh=True, online=False, cpus=3, standard_user=not args.root) as guest:
            if not args.root:
                guest.open_terminal()
            guest.command("wxe setup", expected_status=0)
            for name in packages:
                guest.command(f"wxe run c:/windows/{engine}/msiexec.exe /i c:/{name} /qn")
            guest.command("sync", expected_status=0)
            log = guest.log
    verify(log.read_bytes(), uid, registry=True, x64=args.x64)


if __name__ == "__main__":
    main()
