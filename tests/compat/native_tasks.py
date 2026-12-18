#!/usr/bin/env python3
"""Check a native task limit across an anyOS fork and LXE and WXE launches."""
import subprocess

from linux_gui import HERE, boot, check, parser, stage


def prepare(root, opt):
    src = HERE / "native-tasks.c"
    repo = HERE.parents[1]
    obj = root.parent / "tasks.o"
    bindir = root / "System/bin"
    subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                    "-mno-red-zone", "-I", repo / "include", "-c", src, "-o", obj], check=True)
    subprocess.run(["ld.lld", "-T", repo / "libs/stdlib/link.ld", "--oformat=binary",
                    obj, "-o", bindir / "tasktest"], check=True)
    subprocess.run(["clang", "-O2", "-target", "x86_64-pc-windows-msvc", "-ffreestanding",
                    "-DPROBE_PE", "-c", src, "-o", obj], check=True)
    subprocess.run(["lld-link", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
                    f"/out:{bindir / 'tasklimit.exe'}", obj], check=True)
    subprocess.run(["cc", "-DPROBE_LINUX", "-O2", "-static", src, "-o", opt / "tasklimit"], check=True)


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args, prepare)
    with boot(args, disk, fresh=not args.image) as guest:
        guest.command("wxe init")
        check(b"NATIVE TASK LIMIT PASS" in guest.command("tasktest"),
              "native limits, inheritance, denial counters or exit recovery failed")
    print("PASS native, LXE and WXE task admission")


if __name__ == "__main__":
    main()
