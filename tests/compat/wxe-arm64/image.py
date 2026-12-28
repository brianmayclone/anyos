#!/usr/bin/env python3
"""Exercise the installed ARM64 Windows runtime from the stock desktop."""
import argparse
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from run import Guest

PROGRAMS = tuple(f"wxe-{name}.exe" for name in (
    "sharedpage", "console", "child", "spawn", "port", "process", "continue", "duplicate",
    "listing", "openopts", "pipe", "pipecall", "streams", "pool", "base", "files", "fileinfo",
    "registry", "random", "net", "watch", "term", "events", "heap", "fiber",
    "math", "crtthread", "cxx", "fiberseh", "fiberescape", "activate", "classes", "variant",
    "dialog", "gdiplus", "keyboard", "keymap", "gitapi", "ole", "combase", "shell", "paths", "version", "window", "sharedpage",
))

# What programs need from the kernel and the loader on this processor.
LOW_LEVEL = tuple(f"wxe-{name}.exe" for name in (
    "ntdll", "calls", "translated", "x86entry", "threads", "x18", "context", "seh", "traps", "memory-order", "unaligned",
    "libraries", "refused", "stdio", "gdi", "cxx-simple", "cxx-terminate", "cxx-runtime",
))
OTHER_EXIT = {"wxe-fiberescape.exe": 0xe0123456, "wxe-refused.exe": 0xc0000142}

SHARED = (
    "filetime", "fileidentity", "createfile2", "registryspeed", "pipehandle",
    "pipewait", "windowsize", "windowtext", "staticwindow", "menu", "accel", "editlines", "combo", "tabs", "loopwakes",
    "timerthread", "messagelimit", "focus", "messagerect",
    "gdipquality", "gdipshapes", "gdiptext", "gdipwindow", "measuretext",
    "hiddenpaint", "sysbrush", "fixedtext", "dibcolors", "clipregion",
)

ZERO_EXIT = {f"wxe-{name}.exe" for name in (
    *SHARED, "events", "continue", "duplicate", "listing", "openopts", "pipecall", "keymap",
)}


def stage(work, image, fixtures, mkimage):
    # Stage the programs and their private COM server. Runtime DLLs come from the image.
    folder = work / "add/System/var/wxe/drive_c/test"
    folder.mkdir(parents=True)
    for program in (*dict.fromkeys(PROGRAMS), "wxe-factory.dll", "wxe-events.dll", "wxe-attach.dll", "wxe-plugin.dll", "wxe-refuse.dll"):
        shutil.copyfile(fixtures / program, folder / program)
    if "wxe-gdiplus.exe" in PROGRAMS:
        root = Path(__file__).resolve().parents[3]
        shutil.copyfile(root / "sysroot/System/fonts/jetbrains-mono.ttf", folder / "private.ttf")
    if "wxe-pickers.exe" in PROGRAMS:
        (folder / "picker").mkdir()
        (folder / "picker/input.txt").write_text("picker input")
    # Real PE32 and PE32+ files, used only to check architecture rejection.
    for cpu, machine in (("i686", "x86"), ("x86_64", "x64")):
        obj = work / (machine + ".obj")
        subprocess.run(["clang", "-target", cpu + "-pc-windows-msvc", "-x", "c", "-",
                        "-c", "-o", obj], input=b"int entry(void) { return 1; }", check=True)
        subprocess.run(["lld-link", "/nodefaultlib", "/threads:2", "/entry:entry",
                        "/subsystem:console", "/machine:" + machine, obj,
                        "/out:" + str(folder / (machine + ".exe"))], check=True)
    disk = work / "test.img"
    shutil.copyfile(image, disk)
    size, remain = divmod(disk.stat().st_size, 1024 * 1024)
    if remain:
        raise ValueError("Expected a raw anyOS disk with a whole number of MiB")
    subprocess.run([mkimage.resolve(), "--arm64", "--image-size", str(size),
                    "--sysroot", "add", "--output", disk.name], cwd=work, check=True,
                   stdout=subprocess.DEVNULL)


def sign_in(guest, again=False):
    """Leaves a terminal open."""
    guest.wait_login_ready()
    time.sleep(1.5)
    # Stock account picker, standard user. No installer elevation. After the
    # first time the account is chosen already.
    for key in () if again else ("down", "down", "right"):
        guest.key(key)
    time.sleep(.8)
    guest.key("ret")
    guest.wait(rb"authentication complete, uid=1000\b|identity switched to uid=1000\b", 30)
    time.sleep(4)
    guest.open_terminal()


def desktop(guest):
    sign_in(guest)
    guest.enter("cd /System/var/wxe/drive_c/test")
    time.sleep(1)
    for program in PROGRAMS:
        guest.enter("wxe " + program)
        if program == "wxe-pickers.exe":
            guest.wait(rb"first_present tid=\d+ win=\d+ size=784x494\b", 30)
            time.sleep(.6)
            guest.key("end")
            guest.key("ret")
            guest.wait(rb"first_present tid=\d+ win=\d+ size=784x534\b", 30)
            time.sleep(.6)
            guest.enter("output")
        expected = OTHER_EXIT.get(program, 0 if program in ZERO_EXIT else 42)
        out = guest.finish_windows(expected, timeout=60)
        time.sleep(.6)
        if program == "wxe-console.exe" and b"wxe-console OK threads=4 rounds=100000" not in out:
            raise RuntimeError("Missing console output")
        print(f"PASS Terminal {program} exit {expected}", flush=True)


def check(work, kernel, run=desktop, cpu="cortex-a72", memory="1G", *, wav=False, keep=False, resolution=None):
    gpu = "virtio-gpu-device"
    if resolution:
        width, height = resolution
        gpu += f",xres={width:d},yres={height:d}"
    args = ["qemu-system-aarch64", "-M", "virt,gic-version=3", "-cpu", cpu,
            "-m", memory, "-smp", "4", "-kernel", kernel.resolve(), "-device", gpu,
            "-device", "virtio-keyboard-device", "-device", "virtio-mouse-device",
            "-drive", "if=none,id=d0,file=test.img,format=raw,snapshot=" + ("off" if keep else "on"),
            "-device", "virtio-blk-device,drive=d0", "-display", "none", "-nic", "none",
            "-monitor", "unix:mon,server=on,wait=off", "-serial", "file:serial", "-no-reboot"]
    if wav:
        args += ["-audiodev", "wav,id=pcm,path=output.wav,out.frequency=48000",
                 "-device", "intel-hda", "-device", "hda-output,audiodev=pcm"]
    (work / "mon").unlink(missing_ok=True)
    with subprocess.Popen(args, cwd=work) as proc, socket.socket(socket.AF_UNIX) as monitor:
        try:
            monitor.settimeout(10)
            for _ in range(100):
                if (work / "mon").exists() or proc.poll() is not None:
                    break
                time.sleep(.1)
            monitor.connect(str(work / "mon"))
            run(Guest(proc, monitor, work / "serial", True))
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()


if __name__ == "__main__":
    build = Path("build/arm64")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kernel", type=Path, default=build / "kernel.elf")
    parser.add_argument("--image", type=Path, default=build / "anyos.img")
    parser.add_argument("--fixtures", type=Path, default=Path(".work/wxe-user"))
    parser.add_argument("--log", type=Path, help="keeps the serial log here")
    cases = parser.add_mutually_exclusive_group()
    cases.add_argument("--shared", nargs="+", choices=SHARED, help="run selected shared Windows tests")
    cases.add_argument("--clipboard", action="store_true", help="check three local clipboard formats and cross-process text")
    cases.add_argument("--file-dialogs", action="store_true", help="run only the interactive open and save probe")
    cases.add_argument("--low-level", action="store_true", help="run the programs that test the kernel and the loader")
    parser.add_argument("--cpu", default="cortex-a72")
    options = parser.parse_args()
    if options.low_level:
        PROGRAMS = LOW_LEVEL
    if options.clipboard:
        PROGRAMS = ("wxe-clipwrite.exe", "wxe-clipread.exe")
    if options.file_dialogs:
        PROGRAMS = ("wxe-pickers.exe",)
    if options.shared:
        PROGRAMS = tuple(f"wxe-{name}.exe" for name in options.shared)
    with tempfile.TemporaryDirectory(prefix="wxe-arm64-") as tmp:
        work = Path(tmp)
        stage(work, options.image, options.fixtures, build / "tools/mkimage")
        try:
            check(work, options.kernel, cpu=options.cpu)
        except Exception:
            if (work / "serial").exists():
                for line in (work / "serial").read_text(errors="replace").splitlines()[-100:]:
                    if "lxe exit:" in line or "wxe" in line.lower() or "panic" in line.lower():
                        print(line, file=sys.stderr)
            raise
        finally:
            if options.log and (work / "serial").exists():
                shutil.copyfile(work / "serial", options.log)
