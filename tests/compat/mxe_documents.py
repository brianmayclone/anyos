#!/usr/bin/env python3
"""Mac programs and documents that a user opens: a program that lies unpacked in
a folder is installed, says which documents it opens, and gets them, when it
starts and while it runs. The first document comes from `open`, as from a Mac
program that shows a file. All paths have spaces and umlauts, as downloads do."""
import os
from pathlib import Path
import plistlib
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/documents")
import guest_files
from common_base import DISK, ROOT, overlay
from linux_gui import boot, check, parser
from mxe_user import ALLOW, PERMISSION
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer

PLACE = "/Users/Shared/Neue Äpfel"
NOTES = "/Users/Shared/opened.txt"
TYPES = {"CFBundleDocumentTypes": [
    {"CFBundleTypeExtensions": ["drp"], "CFBundleTypeRole": "Editor"},
    {"LSItemContentTypes": ["com.microsoft.bmp", "org.example.bag"]},
    {"CFBundleTypeExtensions": ["hidden"], "CFBundleTypeRole": "None"}],
    "UTExportedTypeDeclarations": [{"UTTypeIdentifier": "org.example.bag", "UTTypeConformsTo": ["com.apple.package"],
                                    "UTTypeTagSpecification": {"public.filename-extension": ["bag"]}}]}
OPENS = "opens=.drp .bmp=image/bmp .bag .bag/"


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
    cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
    cli.add_argument("--root", type=Path, required=True, help="libraries built by system/mxe/libraries.py")
    cli.add_argument("--arm64", action="store_true", help="they and the program are for Apple processors")
    cli.add_argument("--opener", type=Path, required=True, help="the test program tests/mxe/opener.m")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    args = cli.parse_args()
    base, args.output = args.base.resolve(strict=True), args.output.resolve()
    args.output.mkdir(parents=True)
    files = [(args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), "/System/bin/mxe")]
    root = "/System/mxe/root-arm64" if args.arm64 else "/System/mxe/root"
    files += [(p.resolve(), f"{root}/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file()]

    def put(name, data, target):
        path = args.output / name
        path.write_bytes(data)
        files.append((path, target))
    for name in ("Öffner", "Addresses"):
        info = {"CFBundleIdentifier": f"org.example.{name.encode('ascii', 'ignore').decode()}", "CFBundleExecutable": name, "CFBundleShortVersionString": "1.0", **TYPES}
        put(f"{name}.plist", plistlib.dumps(info), f"{PLACE}/{name}.app/Contents/Info.plist")
        files.append((args.opener.resolve(strict=True), f"{PLACE}/{name}.app/Contents/MacOS/{name}"))
    documents = [f"{PLACE}/Bild für Oma {n}.drp" for n in range(3)]
    for n, path in enumerate(documents):
        put(f"document{n}", b"x", path)
    # `open` before the second program is there: until then only one opens these documents.
    # One script for all, for the windows of the programs take the keys of the terminal.
    more = lambda name: "".join(f'mxe launch "/Applications/{name}.app" "{d}"\n' for d in documents[1:]) + "sleep 2\n"
    script = f'mxe install "{PLACE}/Öffner.app"\ncd "{PLACE}"\nmxe run {root}/usr/bin/open "{Path(documents[0]).name}"\nsleep 25\n' + more("Öffner")
    script += f'mxe install "{PLACE}/Addresses.app"\nmxe launch "/Applications/Addresses.app" "{documents[0]}" &\nsleep 12\n' + more("Addresses")
    put("documents.sh", (script + "sync\necho DOCUMENTS-DONE\n").encode(), "/Users/Shared/documents.sh")
    disk = args.output / "test.qcow2"
    overlay(base, disk, files)
    if args.kernel:
        import subprocess
        flat = args.output / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    args.persistent_overlay = True  # The results are read from the disk afterwards.
    socket = str(args.output / "q")
    with boot(args, disk, fresh=True, qmp=socket) as guest:
        guest.enter("sh /Users/Shared/documents.sh")
        # The desktop starts the program and asks as at every first start.
        guest.wait(PERMISSION, 90)
        time.sleep(2)
        guest.screenshot("permission")
        with pointer(guest, socket) as mouse:
            mouse(ALLOW, "left-down", "left-up")
        guest.wait(rb"DOCUMENTS-DONE", 150)
        guest.screenshot("documents")
    confs = [f"/Applications/{name}.app/Info.conf" for name in ("Öffner", "Addresses")]
    found = guest_files.read(disk, [NOTES, *confs])
    failures = []

    def expect(good, what):
        print("PASS" if good else "FAIL", what, flush=True)
        if not good:
            failures.append(what)
    for path in confs:
        expect(OPENS in found.get(path, b"").decode().splitlines(), f"{path} names its documents")
    notes = [line.split(" ", 3) for line in found.get(NOTES, b"").decode().splitlines()]
    for kind in ("file", "address"):
        mine = [n for n in notes if n[1] == kind]
        expect([n[3] for n in mine] == documents, f"every document arrived as {kind}: {[n[3] for n in mine]}")
        expect(all(n[2] == "found" for n in mine), f"the program finds them ({kind})")
        expect(len({n[0] for n in mine}) == 1, f"one program took all of them ({kind})")
    check(not failures, f"failed: {', '.join(failures)}")


if __name__ == "__main__":
    main()
