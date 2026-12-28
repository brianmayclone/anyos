#!/usr/bin/env python3
"""Load kernel modules in a small anyOS guest (Linux/KVM, OVMF).

The image holds the kernel, the given modules and their list, no user space.
Without --module one of the tests below is built and used.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
import vm_preview
from vm_process import vm_process

FLAGS = ["--target=x86_64-unknown-none", "-std=gnu11", "-O2", "-ffreestanding", "-fno-pic",
         "-mno-red-zone", "-mgeneral-regs-only", "-mcmodel=kernel", "-fno-stack-protector",
         "-Wall", "-Wextra", "-Werror"]


TESTS = {"services": ["tests/drivers/module_services.c"],
         "nvidia-port": ["tests/drivers/nvidia_port.c", "drivers/gpu/nvidia/rm/port.c"]}


# Variants of module_live.c, see its FAULT, and the kernel they name
LIVE = {"live": 0, "keeps-irq": 1, "keeps-thread": 2, "keeps-dma": 3, "keeps-memory": 4, "bad-init": 5, "bad-exit": 6, "heap-table": 7,
        "other-kernel": 0, "unnamed": 0}


def compile_live(work, variants=LIVE):
    source = subprocess.run([sys.executable, ROOT / "scripts/with_source.py"], check=True, capture_output=True,
                            text=True).stdout.strip()
    modules = []
    for name, fault in variants.items():
        kernel = {"other-kernel": "0123", "unnamed": None}.get(name, source)
        modules.append(work / f"{name}.mod")
        subprocess.run(["clang", *FLAGS, "-I", ROOT / "drivers/module/include", f"-DFAULT={fault}",
                        f'-DANYOS_MODULE="{name}"', *([f'-DANYOS_KERNEL="{kernel}"'] if kernel else []),
                        "-c", ROOT / "tests/drivers/module_live.c", "-o", modules[-1]], check=True)
    return modules


def compile_test(work, name):
    objects = []
    for i, source in enumerate(TESTS[name]):
        objects.append(work / f"{i}.o")
        subprocess.run(["clang", *FLAGS, "-I", ROOT / "drivers/module/include",
                        "-c", ROOT / source, "-o", objects[-1]], check=True)
    module = work / f"{name}.mod"
    subprocess.run(["ld", "-r", "-d", *objects, "-o", module], check=True)
    return module


def compile_template(work):
    """The driver and the test program of a new project in anyOS Studio."""
    text = (ROOT / "apps/anycode/src/logic/driver_project.rs").read_text()
    source = subprocess.run([sys.executable, ROOT / "scripts/with_source.py"], check=True, capture_output=True,
                            text=True).stdout.strip()
    paths = {}
    for name, file in (("SOURCE", "driver.c"), ("PROGRAM", "test.c"), ("TEST_HEADER", "test.h"), ("TEST_MAIN", "main.c")):
        paths[name] = work / file
        paths[name].write_text(re.search(f'const {name}: &str = r#"(.*?)"#;', text, re.S)[1])
    subprocess.run(["clang", *FLAGS, "-I", ROOT / "drivers/module/include", '-DANYOS_MODULE="demo"',
                    f'-DANYOS_KERNEL="{source}"', "-c", paths["SOURCE"], "-o", work / "demo.mod"], check=True)
    subprocess.run(["gcc", "-std=gnu11", "-O1", "-Wall", "-Wextra", "-Werror", "-static", '-DDEVICE="/dev/demo"',
                    paths["PROGRAM"], paths["TEST_MAIN"], "-o", work / "demo-test"], check=True)
    (work / "port").write_bytes(b"\xa0\x05")
    return [("driver-name", "string=demo"), ("driver", f"file={work / 'demo.mod'}"),
            ("driver-program", f"file={work / 'demo-test'}"), ("driver-port", f"file={work / 'port'}")]


def linux_program(source, target, bits=64):
    """A program that needs no C library"""
    subprocess.run(["clang", f"--target={'i386' if bits == 32 else 'x86_64'}-linux-gnu", "-static", "-nostdlib", "-ffreestanding",
                    "-fno-stack-protector", "-fno-pic", "-O1", "-Wall", "-Wextra", "-Werror",
                    "-I/usr/include/x86_64-linux-gnu", source, "-o", target], check=True)


def build_image(work, build, modules, files, brightness=None, client=None, root=None, commands=(), sleep=None, bits=64,
                live=None):
    sysroot = work / "sysroot"
    store = sysroot / "System/Drivers/modules"
    store.mkdir(parents=True)
    (sysroot / "System/etc").mkdir()
    for module in modules:
        (store / (module.stem + ".mod")).write_bytes(module.read_bytes())
    names = "".join(module.stem + "\n" for module in modules)
    (sysroot / "System/etc/modules.conf").write_text("# test\n" + ("" if live else names))
    console = sysroot / "System/bin/textmode_console"
    console.parent.mkdir()
    subprocess.run(["clang", "--target=x86_64-unknown-none", "-nostdlib", "-static", "-fuse-ld=bfd",
                    "-Wl,-Ttext-segment=0x08000000,-z,noexecstack,--build-id=none",
                    *(["-ffreestanding", "-fno-stack-protector", "-fno-pic", "-mgeneral-regs-only", "-O1"] if live else []),
                    *(["-DCLOSED"] if live == "closed" else []),
                    *([f"-DBRIGHTNESS={brightness}"] if brightness else []),
                    *([f"-DSLEEP={sleep}"] if sleep else []),
                    *(["-DLINUX"] if client else []), ROOT / "tests/drivers" / ("live_console.c" if live else "idle.S"),
                    "-o", console], check=True)
    if client:
        linux_program(client, console.parent / "client", bits)
    for item in files:
        source, _, target = item.partition("=")
        target = sysroot / target.lstrip("/")
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(Path(source).read_bytes())
    if root:
        rootfs = sysroot / "System/var/lxe/rootfs"
        shutil.copytree(root, rootfs, symlinks=True)
        (rootfs / "commands").write_text("".join(line + "\n" for line in ([] if not modules else ["/dev/dri/renderD128"]) + list(commands)))
    used = sum(p.stat().st_size for p in sysroot.rglob("*") if p.is_file()) >> 20
    image = work / "anyos.img"
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
                    "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", image, "--sysroot", sysroot,
                    "--image-size", str(192 + 2 * used), "--reset"],
                   check=True, stdout=subprocess.DEVNULL)
    return image


def software_vulkan(renderer, display=":88"):
    """Environment and X server for a virtual card that no graphics card of the host computes."""
    server = next(renderer.resolve().glob("**/virgl_render_server"))
    library = next(renderer.resolve().glob("**/libvirglrenderer.so.1"))
    env = {k: v for k, v in os.environ.items() if k != "WAYLAND_DISPLAY"}
    env.update(DISPLAY=display, SDL_VIDEODRIVER="x11", LIBGL_ALWAYS_SOFTWARE="1", GALLIUM_DRIVER="llvmpipe",
               __GLX_VENDOR_LIBRARY_NAME="mesa", __EGL_VENDOR_LIBRARY_FILENAMES="/usr/share/glvnd/egl_vendor.d/50_mesa.json",
               VK_DRIVER_FILES="/usr/share/vulkan/icd.d/lvp_icd.json", RENDER_SERVER_EXEC_PATH=str(server),
               LD_LIBRARY_PATH=str(library.parent))
    screen = subprocess.Popen(["Xvfb", display, "-screen", "0", "1280x800x24", "-nolisten", "tcp"], stderr=subprocess.DEVNULL)
    time.sleep(1)
    if screen.poll() is not None:
        raise SystemExit(f"Xvfb {display} did not start")
    return env, screen


def wake(path):
    """Wait until the computer is suspended and wake it a second later."""
    with socket.socket(socket.AF_UNIX) as s:
        while True:
            try:
                s.connect(str(path))
                break
            except (FileNotFoundError, ConnectionRefusedError):
                time.sleep(.05)
        s.sendall(b'{"execute":"qmp_capabilities"}\n')
        for line in s.makefile():
            if json.loads(line).get("event") == "SUSPEND":
                time.sleep(1)
                s.sendall(b'{"execute":"system_wakeup"}\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--build", type=Path, default=ROOT / "build")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--module", type=Path, action="append", default=[])
    parser.add_argument("--test", choices=[*TESTS, "live", "closed", "null", "program"], default="services",
                        help="live loads and unloads at run time, closed tries that without the host's consent, "
                             "null lets a driver of the host use a null pointer, "
                             "program runs the driver and the test program of a new project in anyOS Studio")
    parser.add_argument("--file", action="append", default=[], metavar="SOURCE=TARGET")
    parser.add_argument("--device", action="append", default=[], help="Extra QEMU device")
    parser.add_argument("--acpi", type=Path, action="append", default=[], help="Extra ACPI table")
    parser.add_argument("--memory", type=int, default=2048, help="MiB")
    parser.add_argument("--nvme", action="store_true", help="start from an NVMe disk instead of SATA")
    parser.add_argument("--shared-memory", action="store_true", help="for devices served over vfio-user")
    parser.add_argument("--brightness", type=int, help="Percent that a program in the guest asks for")
    parser.add_argument("--sleep", type=int, metavar="SECONDS",
                        help="suspend to RAM after this time, wake up and run the program again")
    parser.add_argument("--bits", type=int, choices=(32, 64), default=64, help="Word size of the client")
    parser.add_argument("--client", type=Path, help="C file of a Linux program to run, without a C library")
    parser.add_argument("--root", type=Path, help="Linux root directory for the guest")
    parser.add_argument("--run", action="append", default=[], metavar="COMMAND",
                        help="Command to run in it, with full paths")
    parser.add_argument("--no-module", action="store_true", help="Only run the programs of --run")
    parser.add_argument("--vulkan", type=Path, metavar="DIR",
                        help="Virtual card with Vulkan on the host's processor, DIR is an installed virglrenderer with Venus")
    parser.add_argument("--window", type=int, default=4, metavar="GB", help="Memory window of the virtual card")
    parser.add_argument("--expect", help="Regular expression for success")
    parser.add_argument("--timeout", type=int, default=50)
    parser.add_argument("--log", type=Path, required=True)
    args = parser.parse_args()
    plain = args.vulkan or args.no_module
    if not args.module and not plain and args.test == "services":
        args.device += ["edu", "pci-testdev,membar=32G"]
        args.client = args.client or ROOT / "tests/drivers/files_client.c"
    live = args.test if not args.module and args.test in ("live", "closed") else None
    null = not args.module and args.test == "null"
    if null:
        args.expect = r"writes to a null pointer[\s\S]*Page Fault addr=0x0*8 [\s\S]*A null pointer was used, 8 bytes"
    program = not args.module and args.test == "program"
    if program:
        args.device += ["edu,dma_mask=0xffffffffffffffff"]
        args.expect = r"5! = 120[\s\S]*Program: ended with code 0[\s\S]*Module demo: unloaded\s"
    if live:
        args.device += ["edu"] * 7
        args.client = ROOT / "tests/drivers/live_client.c"
        args.expect = "LIVE-PASS" if live == "closed" else r"CLIENT PASS[\s\S]*LIVE-PASS"
    if args.run:
        if not args.root:
            parser.error("--run needs --root")
        args.client = args.client or ROOT / "tests/drivers/run_client.c"
    if not args.expect and args.sleep:
        args.expect = r"is back[\s\S]*awake after[\s\S]*CLIENT PASS"
    if not args.expect:
        args.expect = "CLIENT PASS" if plain else r"MODTEST PASS[\s\S]*CLIENT PASS" if args.client else "MODTEST PASS"
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "GPU/Kernel module")
    args.log.parent.mkdir(parents=True, exist_ok=True)
    args.log.write_bytes(b"")
    with tempfile.TemporaryDirectory(prefix="anyos-module-") as work:
        work = Path(work)
        modules = args.module or (compile_live(work) if live else [] if null or program or plain else [compile_test(work, args.test)])
        image = build_image(work, args.build, modules, args.file, args.brightness, args.client,
                            args.root, args.run, args.sleep, args.bits, live)
        command = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4",
                   "-m", str(args.memory), "-machine", "q35", "-display", "none", "-vga", "std",
                   "-nic", "none", "-no-reboot", "-serial", f"file:{args.log.resolve()}",
                   "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
                   "-drive", f"if=none,id=os,format=raw,file={image}",
                   "-device", "nvme,drive=os,serial=anyos" if args.nvme else "ide-hd,drive=os,bus=ide.0"]
        if args.shared_memory:
            command[command.index("q35")] = "q35,memory-backend=ram"
            command += ["-object", f"memory-backend-memfd,id=ram,size={args.memory}M,share=on"]
        screen = None
        if args.vulkan:
            env, screen = software_vulkan(args.vulkan)
            os.environ.clear()
            os.environ.update(env)
            command[command.index("-display") + 1] = "sdl,gl=on"
            command[command.index("-vga") + 1] = "none"
            command += ["-device", f"virtio-vga-gl,xres=1024,yres=768,blob=on,hostmem={args.window}G,venus=on"]
        if live == "live":
            command += ["-fw_cfg", "name=opt/org.anyos/driver-development,string=1"]
        if program:
            command += ["-fw_cfg", "name=opt/org.anyos/driver-development,string=1"]
            for name, value in compile_template(work):
                command += ["-fw_cfg", f"name=opt/org.anyos/{name},{value}"]
        if null:
            driver, = compile_live(work, {"null": 8})
            command += ["-fw_cfg", "name=opt/org.anyos/driver-development,string=1",
                        "-fw_cfg", "name=opt/org.anyos/driver-name,string=null",
                        "-fw_cfg", f"name=opt/org.anyos/driver,file={driver}"]
        for device in args.device:
            command += ["-device", device]
        for table in args.acpi:
            command += ["-acpitable", f"file={table}"]
        monitor = work / "qmp"
        if args.sleep:
            command += ["-qmp", f"unix:{monitor},server=on,wait=off"]
        attach = vm_preview.standalone_monitor(command)
        start = time.monotonic()
        with vm_process(command) as vm:
            attach(vm, args.log)
            if args.sleep:
                threading.Thread(target=wake, args=(monitor,), daemon=True).start()
            result = "timeout"
            while time.monotonic() - start < args.timeout:
                text = args.log.read_text(errors="replace")
                if re.search(args.expect, text):
                    result = "PASS"
                elif re.search("KERNEL PANIC|MODTEST FAIL|CLIENT FAIL|LIVE-FAIL|nobody noticed" + ("" if live else "|Module [a-z0-9-]+: "), text):
                    result = "FAIL"
                elif vm.poll() is not None:
                    result = "guest stopped"
                else:
                    time.sleep(.2)
                    continue
                time.sleep(.5)
                break
        if screen:
            screen.terminate()
            screen.wait()
    print(f"{result} after {time.monotonic() - start:.0f} s, log {args.log}")
    if result != "PASS":
        lines = [l for l in args.log.read_text(errors="replace").splitlines() if l.strip()]
        print("\n".join(lines[-40:]))
        raise SystemExit(1)


if __name__ == "__main__":
    main()
