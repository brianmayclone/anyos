#!/usr/bin/env python3
"""Exercise externally supplied GUI PE32+ programs in offline anyOS snapshots."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import socket
import struct
import subprocess
import tempfile
import time
import zipfile

from PIL import Image, ImageChops
from common_base import overlay
from qmp_mouse import pointer
from run import stage_log_control, Guest, check

APPS = ("notepad", "wordpad", "calculator", "minipaint")
FINISHED = rb"wxe run: process \d+ exited with|\[FATAL\]|EXCEPTION:|PANIC"
HOST = rb"spawn: '/System/bin/wxeui' -> T(\d+) "
FAULT = rb"EXCEPTION:|PANIC|SPIN TIMEOUT|HEAP_LOCK TIMEOUT|AHCI: command timeout"


def stage(path, dest):
    """Reject the wrong architecture and DLLs before starting a VM."""
    raw = path.read_bytes()
    check(len(raw) >= 64 and raw[:2] == b"MZ", f"missing DOS header in {path}")
    pe, = struct.unpack_from("<I", raw, 60)
    check(pe + 96 <= len(raw) and raw[pe:pe+4] == b"PE\0\0", f"invalid PE header in {path}")
    field = lambda offset: struct.unpack_from("<H", raw, pe + offset)[0]
    check(field(4) == 0x8664 and field(24) == 0x20b and field(92) == 2
          and not field(22) & 0x2000, f"{path} must be a GUI x86-64 PE executable")
    print(dest.name, path, hashlib.sha256(raw).hexdigest(), flush=True)
    dest.unlink(missing_ok=True)
    dest.write_bytes(raw)


def build_probe(work, dest):
    imports = {
        "kernel32": ("GetCommandLineW GetStdHandle WriteFile ReadFile CreateFileW "
                     "GetFileSize CloseHandle SetEndOfFile WideCharToMultiByte MultiByteToWideChar "
                     "LoadLibraryA GetProcAddress ExitProcess"),
        "ucrtbase": "__p___argc __p___argv __p___wargv",
        "ntdll": "NtCreateFile",
    }
    libraries = []
    for dll, names in imports.items():
        spec = work / f"{dll}.def"
        spec.write_text(f"LIBRARY {dll}.dll\nEXPORTS\n " + "\n ".join(names.split()) + "\n")
        lib = work / f"{dll}.lib"
        subprocess.run(["llvm-dlltool", "-m", "i386:x86-64", "-d", spec, "-l", lib], check=True)
        libraries.append(lib)
    obj = work / "probe.obj"
    subprocess.run(["clang", "--target=x86_64-pc-windows-msvc", "-ffreestanding",
                    "-fno-stack-protector", "-c", Path(__file__).with_name("windows_document.c"),
                    "-o", obj], check=True)
    dest.unlink(missing_ok=True)
    subprocess.run(["lld-link", "/entry:mainCRTStartup", "/subsystem:console", "/nodefaultlib",
                    f"/out:{dest}", obj, *libraries], check=True)


DRIVE_C = "System/var/wxe/drive_c"
PROBE_PATH = f"{DRIVE_C}/Program Files/Document Test/input/probe.exe"


def stage_document_paths(root, work):
    dest = root / PROBE_PATH
    dest.parent.mkdir(parents=True)
    build_probe(work, dest)
    drive = root / DRIVE_C
    (drive / "sample.rtf").write_bytes(br"{\rtf1\ansi Document path test}")
    with zipfile.ZipFile(drive / "sample.docx", "w") as archive:
        archive.writestr("[Content_Types].xml",
                         '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                         '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                         '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
                         '</Types>')
        archive.writestr("_rels/.rels",
                         '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                         '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>'
                         '</Relationships>')
        archive.writestr("word/document.xml",
                         '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
                         '<w:body><w:p><w:r><w:t>Document path test</w:t></w:r></w:p></w:body></w:document>')


def image(args, work, apps):
    base = (args.base or args.build / "common-base/current").resolve(strict=True)
    print("Shared baseline", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        root = Path(tmp) / "fixtures"
        (root / "System/bin").mkdir(parents=True)
        stage_log_control(root, Path(tmp), "wxetrace", 3)
        for app in apps:
            dest = root / f"System/bin/{app}.exe"
            if app == "pathprobe":
                stage_document_paths(root, Path(tmp))
            elif app in ("openprobe", "saveprobe"):
                subprocess.run(["bash", Path(__file__).with_name("build-pe-placement.sh"),
                                dest, "--save" if app == "saveprobe" else "--open"], check=True)
            else:
                stage(getattr(args, app), dest)
        if args.documents or args.file_dialogs:
            (root / "wxe.txt").write_bytes(b"original text")
        if args.file_dialogs or args.open_dialog:
            # Keep zzx.txt last for the editor tests.
            (root / "Desktop").mkdir()
            (root / "Desktop/zzx.txt").write_bytes(b"original text")
        if args.open_dialog:
            (root / "Desktop/zza.txt").write_bytes(b"second file")
        if args.wide_documents:
            fixture = root / "big.txt"
            fixture.write_bytes(b"\xff\xfe" + ("Grüße Welt\r\n" * 600).encode("utf-16le"))
        if args.guard_documents:
            fixture = root / "long.txt"
            fixture.write_bytes(bytes(97 + i % 26 for i in range(65537)))
            fixture = root / "rich.rtf"
            fixture.write_bytes(br"{\rtf1\ansi Protected \b content\b0.}")
        if args.guard_documents or args.wide_documents:
            build_probe(Path(tmp), root / "System/bin/wxetest.exe")
        disk = work / "windows.qcow2"
        files = [(Path(src), dst) for src, dst in args.put]
        files.extend((f, "/" + f.relative_to(root).as_posix()) for f in root.rglob("*") if f.is_file())
        overlay(base, disk, files)
    return disk


def launch(guest, app, args=""):
    guest.enter(f"wxe run /system/bin/{app}.exe{args}")
    output = guest.wait(HOST + b"|" + FINISHED, 40)
    host = re.search(HOST, output)
    check(host, f"{app} did not launch a WXE window")
    # A verbose syscall record can interrupt the compositor's serial
    # output between a field name and its formatted value on another CPU.
    record = rb"(?:\[\d+\] wxe [^\n]*\n)*"
    pattern = (rb"first_present tid=" + record + host[1] + rb" win=" + record
               + rb"\d+ size=" + record + rb"(\d+)x(\d+)")
    frame = guest.wait(pattern + b"|" + FINISHED, 40)
    shown = re.search(pattern, frame)
    check(shown, f"{app} did not present a window")
    width, height = map(int, shown.groups())
    x, y = (1024 - width) // 2, (768 - height) // 2 + 26
    if app in ("notepad", "wordpad"):
        # Explicit origin, below the menu bar and native title bar.
        x, y = 0, 24 + 26
    check(x >= 0 and y >= 0 and width > 64 and height > 64,
          f"window outside expected desktop geometry {width}x{height}")
    # WordPad sets focus before streaming its document. Wait until the
    # editor has entered GetMessage or started translating accelerators.
    ready = rb"wxe svc (?:0x0132|0x0113)\b" if app in ("notepad", "wordpad") else rb"wxe svc 0x0113\b"
    check(re.search(ready, frame) or re.search(ready, guest.wait(ready + b"|" + FINISHED, 40)),
          f"{app} did not enter its message loop")
    time.sleep(.8)

    def capture(tag, keys=()):
        for key in keys:
            guest.key(key)
        guest.screenshot(tag)
        check(not re.search(FINISHED, guest.log.read_bytes()[guest.offset:]),
              f"{app} stopped during {tag}")
        with Image.open(guest.log.with_name(f"{app}-{tag}.png")) as screen:
            return screen.crop((x+3, y+3, x+width-3, y+height-28)).convert("RGB")

    return capture


def wait_for_exit(guest):
    output = guest.wait(guest.done + b"|" + FAULT, 30)
    check(re.search(rb"wxe run: process \d+ exited with 0\b", output), "no clean PE exit")
    time.sleep(.65)


def close_window(guest):
    guest.key("alt-f4")
    wait_for_exit(guest)


def check_window(guest, app):
    capture = launch(guest, app)
    empty = capture("empty")
    if app == "calculator":
        reference = capture("four", ["4"])
        clear = capture("clear", ["esc"])
        two = capture("two", ["2"])
        result = capture("result", ["bracket_right", "2", "ret"])
        # Compare the complete result line, ignoring the history line.
        bounds = ImageChops.difference(empty, reference).getbbox()
        check(bounds and bounds[3] < empty.height // 2, "digit key did not update display")
        band = (0, max(0, bounds[1]-3), empty.width, bounds[3]+3)
        pixels = lambda img: img.crop(band).tobytes()
        check(pixels(empty) == pixels(clear) and pixels(two) != pixels(clear)
              and pixels(two) != pixels(reference) and pixels(result) == pixels(reference),
              "2 + 2 did not match a separately entered 4")
    else:
        typed = capture("typed", [*"anzos123", "ret", *"pe64"])
        erased = capture("erased", ["backspace"] * 13)
        delta = ImageChops.difference(empty, typed).getbbox()
        check(delta and delta[2]-delta[0] >= 32 and delta[3]-delta[1] >= 18,
              "no visible two-line text input")
        # A blinking caret may differ by a few pixels.
        residue = ImageChops.difference(empty, erased).getbbox()
        check(not residue or residue[2]-residue[0] <= 4, "text did not erase cleanly")
    close_window(guest)


def verify_text(guest, app, path, expected):
    # A separate native process reads the file. Verify actual data and
    # exact length so a stale suffix after shortening cannot go unnoticed.
    output = guest.command(f"hexdump {path.lower()}")
    check(b"|" + expected + b"|" in output
          and f"{len(expected):08X}\n".encode() in output.replace(b"\r", b""),
          f"unexpected {path} bytes after {app} save")


def check_file_dialogs(guest, app):
    """Exercise each editor's own save-as and open commands."""
    capture = launch(guest, app)

    def dialog(tag, size):
        pattern = rb"first_present tid=\d+ win=\d+ size=" + size + rb"\b"
        check(re.search(pattern, guest.wait(pattern + b"|" + FINISHED, 15)),
              f"{app} did not present {tag}")
        guest.screenshot(tag)

    def picker(tag, key):
        guest.key(key)
        # Save includes the name field, Open only needs the action row.
        dialog(tag, b"784x534" if key == "ctrl-s" else b"784x494")

    empty = capture("picker-empty")
    initial = capture("picker-text", [*"probe"])
    text = ImageChops.difference(empty, initial).getbbox()
    check(text and text[2] - text[0] >= 16, "no visible text before Save As")

    def unchanged(frame, action):
        # Modal focus can change the border of the control. Compare the
        # actual text region, with a small tolerance for a blinking caret.
        delta = ImageChops.difference(initial.crop(text), frame.crop(text)).getbbox()
        check(not delta or delta[2] - delta[0] <= 4, f"{action} changed the edit")

    start = guest.offset
    picker("save-existing", "ctrl-s")
    guest.enter("zzx.txt")
    dialog("overwrite-prompt", b"432x126")
    resumed = capture("overwrite-declined", ["ret"])  # default No
    unchanged(resumed, "declining overwrite")
    picker("save-as", "ctrl-s")
    guest.enter("picked.txt")
    if app == "wordpad":
        dialog("plain-text-prompt", b"432x148")
        guest.key("ret")
    unchanged(capture("picker-saved"), "Save As")
    picker("open-cancel", "ctrl-o")
    cancelled = capture("picker-cancelled", ["esc"])
    unchanged(cancelled, "cancelled Open")

    picker("open-file", "ctrl-o")
    # The native picker orders folders before files. The last file is zzx.txt
    # regardless of how many optional Unicode fixtures are installed.
    capture("picker-selection", ["end"])
    capture("picker-loaded", ["ret"])
    check(b"[exfat-commit] path=/Users/root/Desktop/zzx.txt " not in guest.log.read_bytes()[start:],
          f"{app} replaced the existing file despite default No")
    capture("picker-edited", ["end", "3", "ctrl-s"])
    close_window(guest)
    verify_text(guest, app, "/Users/root/Desktop/picked.txt", b"probe")
    verify_text(guest, app, "/Users/root/Desktop/zzx.txt", b"original text3")
    verify_text(guest, app, "/wxe.txt", b"original text")
    print(f"PASS {app} decline overwrite/save as/cancel open/open/edit/save", flush=True)


def check_document(guest, app):
    """Test a longer and a shorter save through the PE's own shortcuts."""
    def verify(expected):
        verify_text(guest, app, "/wxe.txt", expected)

    capture = launch(guest, app, " /wxe.txt")
    source = capture("document", ["end"])
    saved = capture("saved", ["1", "2", "3", "ctrl-s"])
    check(ImageChops.difference(source, saved).getbbox(), "edit did not change the document")
    close_window(guest)
    verify(b"original text123")

    capture = launch(guest, app, " /wxe.txt")
    reopened = capture("reopened", ["end"])
    diff = ImageChops.difference(saved, reopened).getbbox()
    check(not diff or diff[2] - diff[0] <= 4, "reopened text differs from the saved editor")
    capture("shortened", ["ctrl-a", *"short", "ctrl-s"])
    close_window(guest)
    verify(b"short")
    print(f"PASS {app} document open/edit/save/reopen/truncate", flush=True)

    def prompt(tag):
        guest.key("alt-f4")
        window = rb"first_present tid=\d+ win=\d+ size=432x\d+"
        check(re.search(window, guest.wait(window + b"|" + FINISHED, 20)),
              f"{app} exited without a save prompt")
        guest.screenshot(tag)

    capture = launch(guest, app, " /wxe.txt")
    edited = capture("unsaved", ["end", "4"])
    start = guest.offset
    prompt("prompt-cancel")
    guest.key("9")  # Must not reach the editor behind a modal dialog.
    guest.key("esc")
    resumed = capture("resumed")
    check(b"[exfat-commit] path=/wxe.txt " not in guest.log.read_bytes()[start:],
          "cancel unexpectedly saved the file")
    diff = ImageChops.difference(edited, resumed).getbbox()
    check(not diff or diff[2] - diff[0] <= 4, "cancel lost unsaved text")
    prompt("prompt-save")
    guest.key("ret")
    wait_for_exit(guest)
    verify(b"short4")
    print(f"PASS {app} cancel close and save on close", flush=True)


def check_wide_document(guest, app):
    def verify():
        output = guest.command("wxe run /system/bin/wxetest.exe /big.txt 7")
        check(b"WXE_WIDE_DOCUMENT_OK" in output and
              re.search(rb"wxe run: process \d+ exited with 37\b", output),
              "UTF-16 document or command-line probe failed")

    verify()
    start = guest.offset
    capture = launch(guest, app, " /big.txt")
    capture("wide-document", ["ctrl-s"])
    close_window(guest)
    # This file's contents do not change. With the verbose serial output
    # enabled by Guest.login, require a write as well as a matching read.
    output = guest.log.read_bytes()[start:guest.offset]
    check(re.search(rb"\[exfat-commit\] path=/big\.txt size=14402 [^\n]*durable=true", output),
          f"no durable UTF-16 save logged for {app}")
    verify()
    print(f"PASS {app} UTF-16 document round trip", flush=True)


def check_rejected_document(guest, app, path, mode):
    start = guest.offset
    tag = path.split(".")[0]
    capture = launch(guest, app, f" /{path}")
    original = capture(tag + "-load-error")
    attempted = capture(tag + "-read-only", ["7"])
    delta = ImageChops.difference(original, attempted).getbbox()
    check(not delta or delta[2] - delta[0] <= 4, "incomplete document accepted editing")
    guest.key("ctrl-s")
    prompt = rb"first_present tid=\d+ win=\d+ size=432x\d+"
    check(re.search(prompt, guest.wait(prompt + b"|" + FINISHED, 15)),
          f"no warning after failed load of {path}")
    guest.screenshot(tag + "-save-warning")
    guest.key("esc")
    time.sleep(.65)
    close_window(guest)
    check(f"[exfat-commit] path=/{path} ".encode() not in guest.log.read_bytes()[start:],
          f"unexpected write to {path}")
    output = guest.command(f"wxe run /system/bin/wxetest.exe /{path} {mode}")
    check(b"WXE_PROTECTED_FILE_OK" in output and
          re.search(rb"wxe run: process \d+ exited with 37\b", output),
          f"damaged {path} after failed document load")
    print(f"PASS {app} rejected {path} remains intact", flush=True)


def check_file_dialog(guest, app, qmp):
    """Cancel, select one file or destination, then exercise multiple Open."""
    guest.enter(f"wxe run /system/bin/{app}.exe")
    save = app == "saveprobe"
    pattern = rb"first_present tid=\d+ win=\d+ size=784x" + (rb"534\b" if save else rb"494\b")

    def dialog(tag):
        check(re.search(pattern, guest.wait(pattern + b"|" + FINISHED, 30)),
              f"missing {app} dialog for {tag}")
        guest.screenshot(tag)

    dialog("cancel")
    guest.key("esc")
    dialog("select")
    if save:
        guest.key("ret")
    else:
        # Stock 1024x768 desktop. The picker starts in the working directory.
        with pointer(guest, qmp) as mouse:
            def click(x, y):
                mouse((x, y), "left-down", "left-up")

            click(80, 231)  # Desktop
            click(760, 481)  # File type
            guest.key("down")  # All -> Text
            guest.key("ret")
            click(264, 182)  # zzx.txt
            guest.screenshot("single")
            click(735, 524)  # Open

            dialog("multiple")
            click(80, 231)
            click(264, 153)  # zza.txt
            guest.screenshot("first")  # Keep the two clicks outside the double-click interval.
            guest.send("sendkey ctrl 600")
            click(264, 182)
            guest.screenshot("both")
            mouse((735, 524))  # Open
            check(not re.search(FINISHED, guest.log.read_bytes()[guest.offset:]),
                  "Open exited before confirming both files")
            mouse("left-down", "left-up")
    wait_for_exit(guest)


def check_document_paths(guest):
    keys = {" ": "spc", ".": "dot", "/": "shift-7", "-": "slash", "_": "shift-slash",
            "y": "z", "z": "y", ":": "shift-dot", "\\": "alt_r-minus"}
    for extension in ("rtf", "docx"):
        # anysh consumes one backslash before passing the tail to wxe.
        for char in rf"wxe run -- /{PROBE_PATH} -- C:\\sample.{extension}":
            guest.key(("shift-" if char.isupper() else "") + keys.get(char.lower(), char.lower()))
        guest.key("ret")
        expected = rf"C:\sample.{extension}".encode()
        check(expected in guest.wait(re.escape(expected) + b"|" + FINISHED, 30),
              f"PE did not open {extension} by its absolute path")
        wait_for_exit(guest)
        print(f"PASS absolute Windows document path ({extension})", flush=True)


def run_app(args, disk, app):
    log = disk.with_name(f"{app}.log")
    with tempfile.TemporaryDirectory() as tmp:
        path = str(Path(tmp) / "monitor")
        cpu = (["-cpu", "qemu64,+sse3,+ssse3,+sse4.1,+sse4.2,+popcnt"] if args.tcg
               else ["-enable-kvm", "-cpu", "host"])
        cmd = [args.qemu, *cpu, "-m", f"{args.memory_mib}M", "-smp", "4", "-display", "none",
               "-vga", "std", "-no-reboot", "-nic", "none", "-serial", f"file:{log}",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"id=disk0,if=none,snapshot=on,format=qcow2,file={disk}",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=disk0,bus=ahci0.0",
               "-monitor", f"unix:{path},server=on,wait=off"]
        if app in ("minipaint", "openprobe"):
            cmd.extend(["-qmp", f"unix:{path}.qmp,server=on,wait=off"])
        with subprocess.Popen(cmd) as proc, socket.socket(socket.AF_UNIX) as sock:
            try:
                sock.settimeout(60)
                for _ in range(100):
                    if Path(path).exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.connect(path)
                guest = Guest(proc, sock, log, args.tcg)
                guest.login(False)
                guest.command("wxetrace")
                check(b"wxe: ready at" in guest.command("wxe setup"), "wxe setup failed")
                editor = app in ("notepad", "wordpad")
                if args.guard_documents and editor:
                    check_rejected_document(guest, app, "long.txt", 8)
                    if app == "wordpad":
                        check_rejected_document(guest, app, "rich.rtf", 9)
                if args.wide_documents and editor:
                    check_wide_document(guest, app)
                if app == "pathprobe":
                    check_document_paths(guest)
                elif app in ("openprobe", "saveprobe"):
                    check_file_dialog(guest, app, path + ".qmp")
                elif app == "minipaint":
                    from windows_paint import exercise
                    exercise(guest, path + ".qmp", launch, close_window)
                else:
                    check_window(guest, app)
                if args.file_dialogs and editor:
                    check_file_dialogs(guest, app)
                if args.documents and editor:
                    check_document(guest, app)
                check(not re.search(FAULT, guest.log.read_bytes()), "kernel diagnostics reported a fault")
            finally:
                if proc.poll() is None:
                    try:
                        sock.sendall(f'screendump "{disk.parent / app}.png" -f png\nquit\n'.encode())
                        proc.wait(timeout=5)
                    except (OSError, subprocess.TimeoutExpired):
                        proc.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path(__file__).resolve().parents[2] / "build")
    parser.add_argument("--base", type=Path, help="published common-base version directory")
    parser.add_argument("--put", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"),
                        help="also stage a changed runtime file in the overlay")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--memory-mib", type=int, default=1536, help="RAM for each VM in MiB")
    parser.add_argument("--tcg", action="store_true")
    parser.add_argument("--open-dialog", action="store_true",
                        help="test Win64 IFileOpenDialog with a standalone PE probe")
    parser.add_argument("--save-dialog", action="store_true",
                        help="test Win64 IFileSaveDialog with a standalone PE probe")
    parser.add_argument("--document-paths", action="store_true",
                        help="read RTF and DOCX headers through absolute Windows path arguments")
    parser.add_argument("--documents", action="store_true",
                        help="also save and reopen a disposable text file in each editor")
    parser.add_argument("--file-dialogs", action="store_true",
                        help="exercise Save As, overwrite protection and Open in each editor")
    parser.add_argument("--wide-documents", action="store_true",
                        help="also save a long UTF-16 file and verify its bytes with a PE probe")
    parser.add_argument("--guard-documents", action="store_true",
                        help="check the save warning and file integrity after rejected input")
    for app in APPS:
        parser.add_argument("--" + app, type=Path, metavar="PROGRAM.EXE")
    args = parser.parse_args()
    apps = [name for name in APPS if getattr(args, name)]
    if args.open_dialog:
        apps.append("openprobe")
    if args.save_dialog:
        apps.append("saveprobe")
    if args.document_paths:
        apps.append("pathprobe")
    if not apps:
        parser.error("supply an external x86-64 executable, --open-dialog, --save-dialog or --document-paths")
    edit_tests = args.documents or args.file_dialogs or args.wide_documents or args.guard_documents
    if edit_tests and not (args.notepad or args.wordpad):
        parser.error("document checks require --notepad or --wordpad")
    args.build = args.build.resolve()
    work = Path(tempfile.mkdtemp(dir=args.build, prefix="windows-"))
    print(work, flush=True)
    failed = []
    try:
        disk = image(args, work, apps)
        for app in apps:
            try:
                run_app(args, disk, app)
                print(f"PASS {app}", flush=True)
            except (TimeoutError, RuntimeError, OSError) as exc:
                print(f"FAIL {app} {exc}", flush=True)
                failed.append(app)
    finally:
        (work / "windows.qcow2").unlink(missing_ok=True)
    return int(bool(failed))


if __name__ == "__main__":
    raise SystemExit(main())
