#!/usr/bin/env python3
"""Build a native ARM64 probe and run each check in a private namespace.

The session test serves one request on loopback. The panel test expects no
display and verifies cancellation without interactive file selection.
With --kernel, QEMU also exercises both native anyOS file dialogs.
"""
import argparse
import os
from pathlib import Path
import shutil
import time
import subprocess
import sys
import tempfile

repo = Path(__file__).resolve().parents[2]
os.environ["MXE_ARCH"] = "arm64"
sys.dont_write_bytecode = True
sys.path.insert(0, str(repo / "system/mxe"))
import libraries


CASES = ("gcd", "session", "panel")


def build(root, work, output):
    builder = libraries.Builder(repo / "third_party/llvm-runtimes", work, root, jobs=1)
    (work / "CoreFoundation").symlink_to(builder.cf / "include", target_is_directory=True)
    flags = [*builder.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", work,
             "-fobjc-runtime=macosx-11", "-fobjc-arc", "-fblocks", "-fconstant-cfstrings"]
    frameworks = root / "System/Library/Frameworks"
    libs = [frameworks / f"{name}.framework" / name for name in ("AppKit", "Foundation")]
    libs.append(root / "usr/lib/libobjc.A.dylib")
    with builder.pool:
        objects = builder.objects("probe", [repo / "tests/mxe/frameworks-arm64.m"], flags)
        libraries.run("ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                      "11.0", "11.0", "-syslibroot", root, *objects, *libs,
                      builder.libsystem(objects, libs), "-o", output)


def desktop(guest):
    from mxe_native_arm64 import image
    image.sign_in(guest)
    for name in ("gcd", "session"):
        data = guest.command("mxe run /probe " + name, 120)
        if b"spawn: '/System/mxe/bin/mxe-host'" not in data or f"PASS {name}".encode() not in data:
            raise RuntimeError(f"missing guest result for {name}")
        print(f"PASS guest {name}", flush=True)

    guest.enter("mxe run /probe picker")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=784x494\b", 30)
    time.sleep(.65)
    guest.key("end")
    guest.key("ret")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=784x534\b", 30)
    time.sleep(.65)
    guest.key("ret")
    if b"PASS picker" not in guest.wait(guest.done, 30):
        raise RuntimeError("missing open and save selections")
    print("PASS guest picker", flush=True)


def guest_test(work, program, args):
    from mxe_native_arm64 import image
    root = work / "add"
    (root / "picker").mkdir(parents=True)
    (root / "picker/input.txt").write_text("input")
    shutil.copyfile(program, root / "probe")
    if args.host:
        folder = root / "System/mxe/bin"
        folder.mkdir(parents=True)
        shutil.copyfile(args.host, folder / "mxe-host")
    disk = work / "test.img"
    shutil.copyfile(args.image, disk)
    size, remain = divmod(disk.stat().st_size, 1024**2)
    if remain:
        raise ValueError("Expected a raw anyOS disk with a whole number of MiB")
    subprocess.run([args.mkimage.resolve(), "--arm64", "--image-size", str(size),
                    "--sysroot", "add", "--output", disk.name], cwd=work, check=True,
                   stdout=subprocess.DEVNULL)
    image.check(work, args.kernel, desktop, cpu="max", memory="2G")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("tree", type=Path, help="System/mxe directory from a full ARM64 MXE build")
    cli.add_argument("--host", type=Path, help="override mxe-host")
    cli.add_argument("--emit", type=Path, help="keep the Mach-O probe for guest testing")
    cli.add_argument("--case", choices=CASES)
    base = Path("build/arm64")
    cli.add_argument("--kernel", type=Path, help="also test GCD, loopback and file selections on a disposable disk")
    cli.add_argument("--image", type=Path, default=base / "anyos-mxe.img")
    cli.add_argument("--mkimage", type=Path, default=base / "tools/mkimage")
    args = cli.parse_args()
    if args.case and args.kernel:
        cli.error("--case selects an isolated host test only")
    root = args.tree.resolve() / "root-arm64"
    host = (args.host or args.tree / "bin/mxe-host").resolve()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        program = (args.emit or work / "probe-arm64").resolve()
        build(root, work, program)
        failed = []
        for name in [args.case] if args.case else CASES:
            cmd = ["bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--cap-drop", "ALL",
                   "--clearenv", "--setenv", "HOME", "/tmp", "--setenv", "TMPDIR", "/tmp",
                   "--setenv", "MXE_ROOT", "/mxe", "--ro-bind", root, "/mxe",
                   "--ro-bind", host, "/host", "--ro-bind", program, "/probe",
                   "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp",
                   "--chdir", "/tmp", "--", "/host", "/probe", name]
            try:
                result = subprocess.run(cmd, check=True, timeout=15, stdin=subprocess.DEVNULL,
                                        stdout=subprocess.PIPE)
                if f"PASS {name}".encode() not in result.stdout.splitlines():
                    raise RuntimeError(f"missing result for {name}: {result.stdout!r}")
                print(f"PASS {name}", flush=True)
            except (RuntimeError, subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
                print(error, file=sys.stderr)
                failed.append(name)
        if failed:
            sys.exit("Failed: " + ", ".join(failed))
        if args.kernel:
            guest_test(work, program, args)


if __name__ == "__main__":
    main()
