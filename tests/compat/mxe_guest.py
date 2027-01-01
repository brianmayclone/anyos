#!/usr/bin/env python3
"""Run macOS programs on anyOS through the MXE host.

The interface test comes from tests/mxe. Real programs are optional and
supplied locally: --program NAME=FILE copies a Mach-O file into the guest.
"""
import array
from pathlib import Path
import re
import subprocess

from common_base import DISK, ROOT, overlay
import guest_files
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

GUEST = "/System/var/lxe/rootfs/opt/mxe"
NATIVE = "/Users/Shared/mxe"
# The own test programs, see system/mxe/libraries.py.
TESTS = ("cxx", "objc", "dispatch", "foundation", "graphics", "text", "appkit", "nib", "documents", "table", "image",
         "values", "editor", "panel", "layout", "arrange", "shapes", "pieces", "glyphs", "textedit", "layers", "network", "remote", "curl", "signals", "faults", "exceptions",
         "share", "fork", "sound", "more", "xdr", "langinfo", "video", "film", "encode", "drag", "print", "service", "keychain", "trust", "refusals", "undo", "xmltree", "xpc", "cells", "watch", "events", "ports", "zones", "quick", "limit", "surfaces", "places", "libs", "arrays", "matrices")
ACCESS = "/tmp/mxe-access"
BROKEN = "/Applications/Broken.app/Contents/MacOS/Broken"

# Shell commands for programs that --program may supply, and their output.
WORK = {
    "jq": [("mac jq -M -c -n '[3,1,2]|sort|map(.*2)'", "[2,4,6]"),
           ("echo '{\"a\":\"x\"}' | mac jq -r .a", "x"),
           ("mac jq -M -n '1700000000|todate'", '"2023-11-14T22:13:20Z"')],
    "rg": [("mac rg -c '^root:' /etc/passwd", "1"),
           ("mac rg -l --sort path 'root:x:0' /etc | tail -1", "/etc/passwd")],
    "fd": [("mac fd -uu --color never '^passwd$' /etc | sort | tail -1", "/etc/passwd"),
           ("mac fd -uu '^passwd$' /etc -x basename | sort -u", "passwd")],
    "bat": [("mac bat -pp /etc/passwd | cut -d: -f1-6 | head -1", "root:x:0:0:root:/root")],
    "gh": [("mac gh --version | cut -c1-10 | head -1", "gh version")],
}
# Each side looks for a file in vain before the other one creates it.
SHARED = """case $1 in
put) printf new > /opt/mxe/$2;; has) [ "$(cat /opt/mxe/$2)" = new ];; lacks) [ ! -e /opt/mxe/$2 ];;
esac && echo "$1: 1 checks, 0 failures" || echo "$1: 1 checks, 1 failures"
"""
HEADER = """cd /opt/mxe
mkdir -p out
ulimit -S -n 8192 # as programs have it that mxe starts
export MXE_FONTS=/opt/mxe/fonts
mac() { name=$1; shift; timeout 25 bin/mxe-host --argv0 "$name" "/opt/mxe/$name" "$@"; }
"""


def heard(path):
    """The sound test plays 441 Hz, 1 kHz and 2 kHz, half a second each."""
    data = path.read_bytes()[44:]
    pcm = array.array("h", data[:len(data) & ~3])[::2]
    tenths = [sum(a < 0 <= b for a, b in zip(part, part[1:])) * 10
              for part in (pcm[i:i + 4800] for i in range(0, len(pcm) - 4800, 4800)) if max(part) > 8000]
    counts = [sum(abs(hz - wanted) <= 10 for hz in tenths) for wanted in (441, 1000, 2000)]
    check(all(count >= 3 for count in counts), f"wrong sound: {tenths}")
    print("PASS sound recorded by the sound card", counts, flush=True)


def output(guest, command, path, timeout):
    """Runs a command whose output goes to a file of the guest. Kernel messages
    share the serial port and can cut a line of the program in two."""
    try:
        guest.command(f"{command} > {path} 2>&1", timeout)
    except (RuntimeError, AssertionError, TimeoutError, SystemExit) as error:
        guest.key("ctrl-c")  # else what is typed next goes to the program that hangs
        return str(error)
    return ""


def result(files, path, error):
    """What a program wrote, and whether it says that all its checks passed."""
    lines = [line.strip() for line in files.get(path, b"").decode(errors="replace").splitlines()]
    good = not error and any(re.search(r"\d checks, 0 failures$", line) for line in lines)
    shown = [line for line in lines if re.search(r"\d+ failures$", line) or line.startswith(("FAIL", "mxe:"))]
    return good, shown if good else [*(shown or lines[-6:]), *([error] if error else [])]


def fits(line, wanted):
    """Some tests check more where there is a network. None may check less, and nothing may fail."""
    want, found = (re.fullmatch(r"(\w+: )?(\d+)( checks, 0 failures)", text) for text in (wanted, line))
    if not want or not found:
        return line == wanted
    return want[1] == found[1] and int(found[2]) >= int(want[2])


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
    cli.add_argument("--tests", type=Path, required=True, help="output directory of tests/mxe/build.sh")
    cli.add_argument("--root", type=Path, help="libraries built by system/mxe/libraries.py: also run the C++, Objective-C, libdispatch, Foundation and signal tests")
    cli.add_argument("--metal-library", type=Path, help="compiled shaders, see tests/mxe/metal/library.py: also run the test of Metal")
    cli.add_argument("--base", type=Path, default=ROOT / "current", help="published LXE baseline")
    cli.add_argument("--program", action="append", default=[], metavar="NAME=FILE")
    cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
    cli.add_argument("--file", action="append", default=[], help="SOURCE=TARGET, one more file for the guest. A kernel needs the desktop of its own version")
    cli.add_argument("--command", type=Path, help="mxe command of anyOS: also run programs as an own process type")
    args = cli.parse_args()
    programs = dict(item.split("=", 1) for item in args.program)
    check(set(programs) <= set(WORK), f"known programs are {', '.join(WORK)}")
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    files = [(args.host.resolve(strict=True), f"{GUEST}/bin/mxe-host")]
    files += [((args.tests / name).resolve(strict=True), f"{GUEST}/{name}") for name in ("abi-chained", "abi-opcodes", "abi-fixed")]
    files += [(Path(path).resolve(strict=True), f"{GUEST}/{name}") for name, path in programs.items()]
    files += [(Path(source).resolve(strict=True), target) for source, target in (item.split("=", 1) for item in args.file)]
    libraries = []
    if args.root:
        libraries = [(p.resolve(strict=True), str(p.relative_to(args.root))) for p in sorted(args.root.rglob("*")) if p.is_file()]
        check(libraries, "no libraries in --root")
        files += [(path, f"{GUEST}/root/{name}") for path, name in libraries]
        # Linux programs do not see the fonts of anyOS.
        files += [(font, f"{GUEST}/fonts/{font.name}") for font in sorted((Path(__file__).resolve().parents[2] / "sysroot/System/fonts").glob("[ij]*.ttf"))]
        files += [((args.tests / name).resolve(strict=True), f"{GUEST}/{name}") for name in ("libcxx-test.dylib", "slow-test.dylib", "broken-test.dylib", "first-test.dylib", "later-test.dylib", "twice-test.dylib", "plugin/twice-test.dylib", "plugin-test.dylib", *TESTS)]
        if args.metal_library:
            files += [((args.tests / "metal").resolve(strict=True), f"{GUEST}/metal"), *(((args.tests / name).resolve(strict=True), f"{GUEST}/{name}") for name in ("exchange", "pipelines")), (args.metal_library.resolve(strict=True), f"{GUEST}/test.metallib")]
    if args.command:
        files += [(path, f"/System/mxe/root/{name}") for path, name in libraries]
        if libraries:
            files += [((args.tests / name).resolve(strict=True), f"{NATIVE}/{name}") for name in ("libcxx-test.dylib", "slow-test.dylib", "broken-test.dylib", "first-test.dylib", "later-test.dylib", "twice-test.dylib", "plugin/twice-test.dylib", "plugin-test.dylib", *TESTS)]
            files += [(Path(__file__).resolve().parents[1] / "mxe" / name, f"{NATIVE}/{name}") for name in ("shell.sh", "tools.sh", "reports.sh")]
            files += [((args.tests / "objc").resolve(strict=True), BROKEN)]
        files += [(args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"),
                  (args.command.resolve(strict=True), "/System/bin/mxe")]
        if args.anyui:
            files.append((args.anyui.resolve(strict=True), "/Libraries/libanyui.so"))
        files += [((args.tests / name).resolve(strict=True), f"{NATIVE}/{name}") for name in ("abi-chained", "access", *(["confined"] if libraries else []))]
        shared = args.output / "shared.sh"
        shared.write_text(SHARED)
        files.append((shared, f"{GUEST}/shared.sh"))
    checks = [(f"mac {name} | grep -i -e checks -e fail", "162 checks, 0 failures") for name in ("abi-chained", "abi-opcodes", "abi-fixed")]
    if libraries:
        checks += [("mac cxx | grep -i -e checks -e fail", "cxx: 66 checks, 0 failures"),
                   ("mac cxx throw 2>&1 | grep -o 'std::runtime_error: nobody.*'", "std::runtime_error: nobody catches this"),
                   ("mac objc | grep -i -e checks -e fail", "objc: 47 checks, 0 failures"),
                   ("mac objc unknown 2>&1 | grep -o 'undefinedOne.: unrecognized selector'", "undefinedOne]: unrecognized selector"),
                   ("mac dispatch | grep -i -e checks -e fail", "dispatch: 76 checks, 0 failures"),
                   ("mac foundation | grep -i -e checks -e fail", "foundation: 745 checks, 0 failures"),
                   ("mac graphics | grep -i -e checks -e fail", "graphics: 144 checks, 0 failures"),
                   ("mac text | grep -i -e checks -e fail", "text: 113 checks, 0 failures"),
                   ("mac appkit | grep -i -e checks -e fail", "132 checks, 0 failures"),
                   ("mac nib | grep -i -e checks -e fail", "139 checks, 0 failures"),
                   ("mac documents", "82 checks, 0 failures"),
                   ("mac table | grep -i -e checks -e fail", "61 checks, 0 failures"),
                   ("mac image | grep -i -e checks -e fail", "image: 66 checks, 0 failures"),
                   ("mac editor | grep -i -e checks -e fail", "editor: 35 checks, 0 failures"),
                   ("mac panel | grep -i -e checks -e fail", "panel: 25 checks, 0 failures"),
                   ("mac layout | grep -i -e checks -e fail", "layout: 66 checks, 0 failures"),
                   ("mac arrange | grep -i -e checks -e fail", "arrange: 84 checks, 0 failures"),
                   ("mac shapes | grep -i -e checks -e fail", "shapes: 47 checks, 0 failures"),
                   ("mac pieces | grep -i -e checks -e fail", "pieces: 219 checks, 0 failures"),
                   ("mac glyphs | grep -i -e checks -e fail", "glyphs: 44 checks, 0 failures"),
                   ("mac textedit | grep -i -e checks -e fail", "textedit: 97 checks, 0 failures"),
                   ("mac film | grep -i -e checks -e fail", "film: 164 checks, 0 failures"),
                   ("mac encode | grep -i -e checks -e fail", "encode: 423 checks, 0 failures"),
                   ("mac drag | grep -i -e checks -e fail", "drag: 23 checks, 0 failures"),
                   ("mac print | grep -i -e checks -e fail", "79 checks, 0 failures"),
                   ("mac watch | grep -i -e checks -e fail", "watch: 17 checks, 0 failures"),
                   ("mac events | grep -i -e checks -e fail", "events: 32 checks, 0 failures"),
                   ("mac ports | grep -i -e checks -e fail", "ports: 119 checks, 0 failures"),
                   ("mac zones | grep -i -e checks -e fail", "zones: 50 checks, 0 failures"),
                   ("mac quick | grep -i -e checks -e fail", "6637 checks, 0 failures"),
                   ("mac limit | grep -i -e checks -e fail", "limit: 11 checks, 0 failures"),
                   ("mac surfaces | grep -i -e checks -e fail", "surfaces: 21 checks, 0 failures"),
                   ("mac places | grep -i -e checks -e fail", "places: 100 checks, 0 failures"),
                   ("mac arrays | grep -i -e checks -e fail", "arrays: 68 checks, 0 failures"),
                   ("mac matrices | grep -i -e checks -e fail", "matrices: 47 checks, 0 failures"),
                   ("mac layers | grep -i -e checks -e fail", "layers: 104 checks, 0 failures"),
                   ("mac network | grep -i -e checks -e fail", "network: 31 checks, 0 failures"),
                   ("mac remote | grep -i -e checks -e fail", "remote: 30 checks, 0 failures"),
                   ("mac curl | grep -i -e checks -e fail", "12 checks, 0 failures"),
                   ("mac dispatch deadlock 2>&1 | grep -o 'dispatch_sync waits'", "dispatch_sync waits"),
                   ("mac share | grep -i -e checks -e fail", "share: 69 checks, 0 failures"),
                   ("mac service | grep -i -e checks -e fail", "service: 26 checks, 0 failures"),
                   ("mac keychain | grep -i -e checks -e fail", "keychain: 17 checks, 0 failures"),
                   ("mac refusals | grep -i -e checks -e fail", "refusals: 14 checks, 0 failures"),
                   ("mac trust | grep -i -e checks -e fail", "trust: 8 checks, 0 failures"),
                   ("mac undo | grep -i -e checks -e fail", "undo: 138 checks, 0 failures"),
                   ("mac libs | grep -i -e checks -e fail", "libs: 51 checks, 0 failures"),
                   ("mac xmltree | grep -i -e checks -e fail", "xmltree: 76 checks, 0 failures"),
                   ("mac xpc | grep -i -e checks -e fail", "xpc: 32 checks, 0 failures"),
                   ("mac sound | grep -i -e checks -e fail", "sound: 214 checks, 0 failures"),
                   ("mac signals | grep -i -e checks -e fail", "signals: 9 checks, 0 failures"),
                   ("mac faults | grep -i -e checks -e fail", "faults: 30 checks, 0 failures"),
                   ("mac exceptions | grep -i -e checks -e fail", "exceptions: 28 checks, 0 failures"),
                   # Two more where files have extended attributes, which anyOS lacks.
                   ("mac more | grep -i -e checks -e fail", "more: 158 checks, 0 failures"),
                   ("mac xdr | grep -i -e checks -e fail", "xdr: 35 checks, 0 failures"),
                   ("mac langinfo | grep -i -e checks -e fail", "langinfo: 13 checks, 0 failures"),
                   ("mac values | grep -i -e checks -e fail", "values: 18 checks, 0 failures"),
                   ("mac video | grep -i -e checks -e fail", "video: 18 checks, 0 failures")]
        if args.metal_library:
            checks.append(("MXE_METAL=1 mac metal /opt/mxe/test.metallib | grep -i -e checks -e fail", "156 checks, 0 failures"))
            checks.append(("mac exchange 6 | grep -i -e checks -e fail -e free", "exchange: 17 checks, 0 failures"))
            checks.append(("mac pipelines 40", "pipelines: 40 of 40 threads right, 0 failures"))
    checks += [item for name in programs for item in WORK[name]]
    # One script in the guest: typed commands are slow and lose quotes.
    script = args.output / "run.sh"
    script.write_text(HEADER + "".join(
        f"{{ {command}; }} > out/{n} 2>&1; echo MXE-END {n}\n" for n, (command, _) in enumerate(checks))
        + "echo MXE-DONE\n")
    files.append((script, f"{GUEST}/run.sh"))
    overlay(base, disk, files)
    if args.kernel:
        flat = args.output / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    failures = []
    args.audio_capture = args.output / "sound.wav"
    args.persistent_overlay = True  # The results are read from the disk afterwards.
    with boot(args, disk, fresh=True) as guest:
        out = guest.command("lxe run /bin/sh /opt/mxe/run.sh", 240).decode(errors="replace")
        native = {}
        if args.command:
            for command in (f"mxe run {NATIVE}/access prepare {ACCESS}", f"chmod 0xF00 {ACCESS}/secret",
                            f"chmod 0xF00 {ACCESS}/closed", f"mxe run {NATIVE}/access check {ACCESS}",
                            *([f"mxe run {NATIVE}/confined /tmp/confined", f"mxe run {NATIVE}/confined /Users/Shared/confined"] if libraries else []),
                            f"mxe run {NATIVE}/access lacks {GUEST}/a",
                            "lxe run /bin/sh /opt/mxe/shared.sh put a",
                            f"mxe run {NATIVE}/access has {GUEST}/a",
                            "lxe run /bin/sh /opt/mxe/shared.sh lacks b",
                            f"mxe run {NATIVE}/access put {GUEST}/b",
                            "lxe run /bin/sh /opt/mxe/shared.sh has b",
                            f"mxe run {NATIVE}/abi-chained",
                            *([f"mxe run {NATIVE}/{name}" for name in TESTS if name not in ("more", "video")]
                              + [f"mxe run /System/mxe/root/bin/sh {NATIVE}/{name}" for name in ("shell.sh", "tools.sh")]
                              + [f"mxe run {BROKEN}", f"mxe run {BROKEN} unknown", f"mxe run /System/mxe/root/bin/sh {NATIVE}/reports.sh"] if libraries else [])):
                path = f"{NATIVE}/out-{len(native)}"
                native[command] = path, output(guest, command, path, 90)
        if args.command and libraries:
            # Programs read the language of the desktop; Swiss German is German to them.
            for language, locale in (("de", "de_DE"), ("gsw", "de_CH"), ("en", "en_US")):
                guest.enter(f"export LANG={language}")  # starts no program to wait for
                said = guest.command(f"mxe run {NATIVE}/foundation locale", 60).decode(errors="replace")
                good = f"locale {locale}, {locale.replace('_', '-')} first" in said
                print("PASS" if good else "FAIL", f"language {language}", flush=True)
                failures += [] if good else [f"language {language}"]
        guest.command("sync", 60)
    texts = guest_files.read(disk, [f"{GUEST}/out/{n}" for n in range(len(checks))] + [path for path, _ in native.values()])
    check("MXE-DONE" in out, f"the guest script did not finish, see {guest.log}")
    if libraries:
        heard(args.audio_capture)
    for n, (command, wanted) in enumerate(checks):
        text = texts.get(f"{GUEST}/out/{n}", b"").decode(errors="replace")
        lines = [line.strip() for line in text.splitlines()]
        good = any(fits(line, wanted) for line in lines)
        print("PASS" if good else "FAIL", command, "" if good else lines[-6:], flush=True)
        if not good:
            failures.append(command)
    for command, (path, error) in native.items():
        good, found = result(texts, path, error)
        good = good or command.startswith("chmod") and not error or command == f"mxe run {BROKEN} unknown"  # reports.sh looks at what it left
        print("PASS" if good else "FAIL", command, found, flush=True)
        if not good:
            failures.append(command)
    check(not failures, f"failed: {', '.join(failures)}")


if __name__ == "__main__":
    main()
