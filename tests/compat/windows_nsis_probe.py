"""Measure an NSIS setup in an offline guest with a fresh clean overlay."""
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import time
from typing import NamedTuple

from common_base import ROOT, overlay
from guest_files import entry_types, read
from linux_gui import boot, parser
from run import check
from windows_setup_frame import add_reference, launch, region

DRIVE = "/System/var/wxe/drive_c/"
SETUP = "nsprobe.exe"
REMOVE = "NsProbe/remove.exe"
PROGRAM = "NsProbe/launch.exe"
ENTRY = DRIVE + "ns-entry.bin"


class Process(NamedTuple):
    start: int
    end: int
    spawn_offset: int
    exit_offset: int


def process(log, suffix):
    pattern = rb"\[(\d+)\] wxe spawn: '[^'\r\n]*/" + re.escape(suffix.encode()) + rb"' -> T(\d+) "
    starts = list(re.finditer(pattern, log))
    check(len(starts) == 1, f"expected one start of {suffix}, got {len(starts)}")
    start, tid = starts[0].groups()
    pattern = rb"\[(\d+)\] lxe exit: tid=" + tid + rb" parent=\d+ code=(\d+) "
    ends = list(re.finditer(pattern, log))
    check(len(ends) == 1 and ends[0][2] == b"0", f"{suffix} exit: {ends}")
    end = int(ends[0][1])
    check(starts[0].end() <= ends[0].start() and int(start) <= end, f"{suffix} exit preceded start")
    return Process(int(start), end, starts[0].start(), ends[0].start())


def phases(records):
    names = b"init install installed uninit remove removed".split()
    lines = records.splitlines()
    check(len(lines) == len(names), "expected six NSIS timing markers")
    ticks = []
    for name, line in zip(names, lines):
        fields = line.split()
        check(len(fields) == 2 and fields[0] == name and fields[1].isdigit()
              and len(fields[1]) <= 10, f"invalid NSIS timing marker for {name.decode()}")
        ticks.append(int(fields[1]))
    check(ticks == sorted(ticks) and ticks[-1] <= 0xffffffff, f"inconsistent NSIS ticks: {ticks}")
    return ticks


def section_times(records):
    _, begin, end, _, delete, deleted = phases(records)
    return {"install_section": end - begin, "delete_section": deleted - delete}


def timings(log, records, entry=None):
    setup = process(log, SETUP)
    remove = process(log, REMOVE)
    child = process(log, "Un.exe")
    # Log order breaks ties within a guest tick. The launcher may exit
    # on either side of the temporary uninstaller's start and exit.
    check(setup.exit_offset < remove.spawn_offset < child.spawn_offset,
          "inconsistent installer process order")
    init, begin, end, uninit, delete, deleted = phases(records)
    stamps = [setup.start, init, begin, end, setup.end, remove.start, child.start,
              uninit, delete, deleted, child.end]
    check(stamps == sorted(stamps), f"inconsistent guest times: {stamps}")
    launch = {}
    if entry is not None:
        check(len(entry) == 4, "expected one PE32 entry tick")
        tick = int.from_bytes(entry, "little")
        program = process(log, PROGRAM)
        check(setup.exit_offset < program.spawn_offset and program.exit_offset < remove.spawn_offset,
              "inconsistent installed program order")
        check(setup.end <= program.start <= tick <= program.end <= remove.start,
              "inconsistent launch times")
        launch = {"launch_to_entry": tick - program.start, "launch_total": program.end - program.start}
    return {"start_to_init": init - setup.start, "install_section": end - begin,
            "setup_total": setup.end - setup.start, **launch,
            "uninstall_to_worker": child.start - remove.start,
            "worker_to_init": uninit - child.start, "uninstall_to_init": uninit - remove.start,
            "delete_section": deleted - delete, "uninstall_total": max(child.end, remove.end) - remove.start}


def removal_services(log):
    """Count logged records between spawns. The trace has no process IDs."""
    start = process(log, REMOVE).spawn_offset
    stop = process(log, "Un.exe").spawn_offset
    check(start < stop, "temporary uninstaller preceded launcher")
    services = re.findall(rb"wxe svc 0x([0-9a-f]{4}) ", log[start:stop])
    if not services:
        return None
    return {"total": len(services), "registry": services.count(b"0336"),
            "language": services.count(b"0322")}


def worker_path(log):
    workers = re.findall(rb"wxe spawn: '([^'\r\n]+/Temp/~nsu[^/']+\.tmp/Un\.exe)' -> T\d+ ", log)
    check(len(workers) == 1, "expected a unique temporary uninstaller path")
    worker = workers[0].decode()
    check(worker.startswith(DRIVE), "temporary uninstaller outside the test drive")
    return worker


def deletion_counts(log, ini):
    """Count exact NSIS fallback records without resolving any INI paths."""
    if ini is None:
        return None
    worker = b"C:\\" + worker_path(log).removeprefix(DRIVE).encode().replace(b"/", b"\\")
    directory = worker.rsplit(b"\\", 1)[0]
    counts = {"directory": 0, "worker": 0}
    rename = False
    for line in ini.splitlines():
        if line.startswith(b"["):
            rename = line == b"[Rename]"
        elif rename and line == b"NUL=" + directory:
            counts["directory"] += 1
        elif rename and line == b"NUL=" + worker:
            counts["worker"] += 1
    return counts


def removal_paths(disk, log):
    """Report the temporary worker separately from the installed files."""
    worker = worker_path(log)
    work = worker.rsplit("/", 1)[0]
    temp = work.rsplit("/", 1)[0]
    install = DRIVE + "NsProbe"
    kinds = entry_types(disk, [install, temp, work, worker])
    check(kinds[install] is None, "installation directory remains after removal")
    check(kinds[temp] == "directory", "missing Temp directory after removal")
    return kinds


def show_dialog(guest, command, reference, out, *, box, button):
    # Exclude terminal output behind the dialog, including variable process IDs.
    launch(guest, command, reference, box=box)
    if reference is None:
        time.sleep(6)
        guest.screenshot("reference")
        print("Inspect the reference before running again with --reference")
        return False

    from qmp_mouse import pointer

    guest.screenshot("later")
    check(region(out / "verify-later.png", box) == region(reference, box),
          "dialog changed before confirmation")
    with pointer(guest, str(out / "qmp")) as mouse:
        mouse(button, "left-down", "left-up")
    guest.wait(guest.done, timeout=30)
    time.sleep(.65)
    return True


def main():
    cli = parser(output_required=False)
    cli.add_argument("--markers-only", type=Path, help="read saved NSIS section times without starting a guest")
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--binary", action="store_true", help="install a reproducible 1 MiB binary sample")
    cli.add_argument("--buffer-markers", action="store_true", help="write timestamps after each section")
    cli.add_argument("--launch", action="store_true", help="install and time a PE32 console program")
    cli.add_argument("--dialog", action="store_true", help="install a PE32 dialog program and capture its window")
    cli.add_argument("--wizard", action="store_true", help="show the installer directory page")
    add_reference(cli)
    args = cli.parse_args()
    if args.wizard and args.dialog:
        cli.error("choose either --wizard or --dialog")
    if args.reference and not (args.dialog or args.wizard):
        cli.error("--reference requires --dialog or --wizard")
    if args.dialog:
        if args.launch:
            cli.error("choose either --dialog or --launch")
        args.launch = True
    if args.markers_only is not None:
        if args.output or args.binary or args.launch or args.wizard or args.buffer_markers:
            cli.error("--markers-only cannot be combined with guest run options")
        print("Guest section milliseconds only", section_times(args.markers_only.read_bytes()))
        return
    if not args.output:
        cli.error("--output is required for a guest run")
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a clean baseline")
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    source = Path(__file__).with_suffix(".nsi")
    shutil.copyfile(source, out / source.name)
    payload = (hashlib.shake_256(b"anyOS NSIS test").digest(1 << 20)
               if args.binary else source.read_bytes())
    (out / "payload.bin").write_bytes(payload)
    options = ["-DWIZARD"] if args.wizard else []
    if args.buffer_markers:
        options.append("-DBUFFER_MARKERS")
    if args.launch:
        build = ["sh", source.with_name("build-pe-nsis-launch.sh"), out / "launch.exe"]
        subprocess.run(build + (["--dialog"] if args.dialog else []), check=True)
        options.append("-DLAUNCH")
    subprocess.run(["makensis", "-V2", *options, source.name], cwd=out, check=True)
    exe = out / SETUP
    print(meta["commit"], hashlib.sha256(exe.read_bytes()).hexdigest())
    disk = out / "run.qcow2"
    overlay(base, disk, [(exe, DRIVE + SETUP)])
    args.persistent_overlay = True
    with boot(args, disk, qmp=str(out / "qmp"), fresh=True, online=False, cpus=4) as guest:
        guest.delay = .07
        guest.command("wxe setup", timeout=120)
        setup = "wxe run " + DRIVE + SETUP
        if args.wizard:
            if not show_dialog(guest, setup, args.reference, out,
                               box=(239, 223, 785, 568), button=(728, 546)):
                return
        else:
            guest.command(setup, expected_status=0)
        if args.launch:
            command = "wxe run " + DRIVE + PROGRAM
            if args.dialog:
                if not show_dialog(guest, command, args.reference, out,
                                   box=(302, 321, 722, 470), button=(664, 443)):
                    return
            else:
                guest.command(command, expected_status=0)
            guest.command("cp " + DRIVE + PROGRAM + " /ns-program.bin", expected_status=0)
        # Keep a copy outside the install directory for verification after shutdown.
        guest.command("cp " + DRIVE + "NsProbe/sample.txt /ns-copy.bin", expected_status=0)
        data = guest.command("wxe run " + DRIVE + REMOVE, expected_status=0)
        # The launcher can exit while the temporary uninstaller is still running.
        worker = re.search(rb"/Un\.exe' -> T(\d+) ", data)
        check(worker, "no temporary uninstaller")
        done = rb"lxe exit: tid=" + worker[1] + rb" parent=\d+ code=\d+ "
        if not re.search(done, data):
            guest.wait(done, timeout=30)
        guest.command("sync")

    marker = DRIVE + "ns-times.txt"
    ini = DRIVE + "Windows/wininit.ini"
    paths = [marker, ini, "/ns-copy.bin", DRIVE + "NsProbe/sample.txt", DRIVE + REMOVE]
    if args.launch:
        paths.extend([ENTRY, DRIVE + PROGRAM, "/ns-program.bin"])
    files = read(disk, paths)
    records = files.pop(ini, None)
    entry = None
    if args.launch:
        check(files.pop("/ns-program.bin", None) == (out / "launch.exe").read_bytes(),
              "installed executable differs from input")
        entry = files.pop(ENTRY, b"")
        (out / "entry.bin").write_bytes(entry)
    check(files.pop("/ns-copy.bin", None) == payload, "installed content differs from input")
    print("Verified payload", len(payload), hashlib.sha256(payload).hexdigest())
    check(set(files) == {marker}, f"missing timing file or incomplete removal: {list(files)}")
    (out / "times.txt").write_bytes(files[marker])
    log = guest.log.read_bytes()
    print("Guest milliseconds", timings(log, files[marker], entry))
    print("WXE service records before worker spawn", removal_services(log))
    print("Paths after sync and VM stop", removal_paths(disk, log))
    print("Matching wininit.ini deletion records", deletion_counts(log, records))


if __name__ == "__main__":
    main()
