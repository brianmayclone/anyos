"""Time a trusted, interactive single-file Inno Setup fixture through child launch."""
import hashlib
import json
from pathlib import Path
import re
import time

from common_base import ROOT, overlay
from guest_files import entry_types, read
from linux_gui import boot, parser
from run import check
from windows_setup_frame import add_reference, launch

DRIVE = "/System/var/wxe/drive_c/"
# Include the wizard title. The license text alone can match other builds.
INNO_BOX = (272, 131, 752, 585)
LAUNCHER = rb"\[(\d+)\] wxe spawn: '/System/var/wxe/drive_c/startprobe\.exe' -> T(\d+) \((pe32\+?),"
CHILD = (rb"\[(\d+)\] wxe spawn: '(?P<path>[^'\r\n]+/Temp/is-[^/']+\.tmp/startprobe\.tmp)'"
         rb" -> T(\d+) \((pe32\+?),")


def report(log):
    launches = list(re.finditer(LAUNCHER, log))
    children = list(re.finditer(CHILD, log))
    check(len(launches) == len(children) == 1, "expected one launcher and one temporary setup process")
    start, parent, outer = launches[0].groups()
    child_start, _, child, inner = children[0].groups()
    check(launches[0].end() <= children[0].start(), "temporary setup preceded launcher")
    check(child != parent and int(child_start) >= int(start), "inconsistent setup process records")
    check(not re.search(rb"lxe exit: tid=" + child + rb" ", log[children[0].end():]),
          "setup ended during observation")
    print("Launcher", parent.decode(), outer.decode(), "temporary setup", child.decode(), inner.decode(),
          "guest ms to child", int(child_start) - int(start))
    return parent, child


def cancel(guest, out, parent, child):
    from PIL import Image
    from qmp_mouse import SCREEN, pointer

    check(SCREEN == (1024, 768), "cancel probe requires the default desktop")
    guest.key("esc")
    time.sleep(2)
    guest.screenshot("escape")
    with Image.open(out / "verify-escape.png") as frame:
        check(frame.size == SCREEN, "unexpected screen dimensions")
        # Only click on the inspected English Exit Setup dialog, including both buttons.
        dialog = frame.crop((298, 254, 726, 538)).convert("RGB")
        expected = "90f71fbb9ad1aa68c50d2d978fba69e692995a0c9378410803599692c62830e7"
        check(hashlib.sha256(dialog.tobytes()).hexdigest() == expected, "unrecognized exit prompt")
    with pointer(guest, str(out / "qmp")) as mouse:
        mouse((556, 509), "left-down", "left-up")
    # The PE32+ temporary process can report parent=0 on exit. Identify it
    # by its unique temporary image spawn and retain the observed parent.
    child_exit = rb"lxe exit: tid=" + child + rb" parent=(0|" + parent + rb") code=2 "
    launcher_exit = rb"lxe exit: tid=" + parent + rb" parent=\d+ code=2 "
    # The WXE status line can precede the kernel exit record of the launcher.
    status = rb"wxe run: process " + parent + rb" exited with 2\b"
    # Consume the shell child's own exit too. Otherwise the next command
    # can mistake the WXE cancellation result for its own status.
    wrapper_exit = guest.done.replace(b"code=0 ", b"code=2 ")
    data = b""
    for pattern in (child_exit, launcher_exit, status, wrapper_exit):
        if not re.search(pattern, data):
            data += guest.wait(pattern, timeout=30)
    guest.screenshot("cancelled")
    print("Temporary process exit parent", re.search(child_exit, data)[1].decode(),
          "both processes cancelled with status 2")


def check_cleanup(disk, log, digest):
    matches = list(re.finditer(CHILD, log))
    check(len(matches) == 1, "expected a unique temporary setup path")
    temporary = matches[0]["path"].decode()
    check(temporary.startswith(DRIVE), "temporary setup outside the test drive")
    installer = DRIVE + "startprobe.exe"
    files = read(disk, [installer, temporary])
    check(installer in files and hashlib.sha256(files[installer]).digest() == digest,
          "installer missing or changed after cancellation")
    check(temporary not in files, f"temporary executable remains after cancellation: {temporary}")
    work = temporary.rsplit("/", 1)[0]
    temp = work.rsplit("/", 1)[0]
    kinds = entry_types(disk, [temp, work])
    check(kinds[temp] == "directory", f"missing temporary directory: {temp}")
    check(kinds[work] is None, f"setup work path remains after cancellation: {work}")
    print("Installer unchanged, temporary executable and work directory absent", temporary)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--fixture", type=Path, required=True, help="trusted interactive test setup EXE")
    cli.add_argument("--cancel", action="store_true", help="cancel at the English Exit Setup prompt")
    add_reference(cli)
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a clean baseline")
    source = args.fixture.resolve(strict=True)
    with source.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").digest()
    print(meta["commit"], digest.hex())
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    disk = out / "run.qcow2"
    overlay(base, disk, [(source, DRIVE + "startprobe.exe")])
    args.persistent_overlay = True
    with boot(args, disk, qmp=str(out / "qmp"), fresh=True, online=False, cpus=4) as guest:
        guest.delay = .07
        guest.command("wxe setup", timeout=120)
        launch(guest, "wxe run " + DRIVE + "startprobe.exe", args.reference, box=INNO_BOX)
        guest.wait(CHILD, timeout=45)
        # Record the wizard before any optional cancellation.
        guest.screenshot("first")
        time.sleep(4)
        guest.screenshot("later")
        parent, child = report(guest.log.read_bytes())
        if args.cancel:
            cancel(guest, out, parent, child)
            guest.command("sync", expected_status=0)
    if args.cancel:
        check_cleanup(disk, guest.log.read_bytes(), digest)


if __name__ == "__main__":
    main()
