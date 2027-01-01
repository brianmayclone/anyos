#!/usr/bin/env python3
"""The desktop on a modelled card that fetches what has changed by itself (Linux/KVM, OVMF).

    python3 tests/drivers/desktop_copy.py --card amd|intel --sysroot DIR --bootloader FILE --output DIR

Logs in, scrolls in a terminal and drags its window. After each step the picture
on the screen is compared with the compositor's finished frame, pixel by pixel.
--fault: the card copies wrongly or stops, and the desktop has to go on with the
processor, also in another size. --sizes changes the resolution with the program of screen_size.rs, which
asks as the Settings do. --bootloader is one whose third last entry starts with the driver
("verbose gpu=i915" instead of "bootlog gpu=i915", or with gpu=amdgpu). --sysroot is changed.
"""
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import time

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "tests/drivers")]
import amd_boot
import amd_tables
import intel_boot
import linux_gui

# Smaller, larger than the monitor prefers, one it does not have, and back
SIZES = ((1024, 768, 0), (1920, 1200, 0), (1234, 1000, 5), (1280, 1024, 0), (1920, 1080, 0))
SYSTEM_MENU, SLEEP = 20, 227  # places in the menu bar and in its first menu
CARDS = {"amd": ("amd_gpu.py", "amdgpu.mod"), "intel": ("intel_gpu.py", "i915.mod")}

# A built-in panel has one size, the card enlarges the usual smaller ones
PANEL_SIZES = ((1024, 768, 0), (1234, 1000, 5), (1280, 800, 0), (1920, 1080, 0))


def size_program(folder, to):
    """tests/drivers/screen_size.rs for the guest"""
    work = folder / "program"
    work.mkdir(exist_ok=True)
    (work / "Cargo.toml").write_text(f"""
[package]
name = "screensize"
version = "0.1.0"
edition = "2021"
[[bin]]
name = "screensize"
path = "{ROOT}/tests/drivers/screen_size.rs"
[dependencies]
anyos_std = {{ path = "{ROOT}/libs/stdlib" }}
libdisplay_client = {{ path = "{ROOT}/libs/libdisplay_client" }}
[profile.release]
panic = "abort"
[workspace]
""")
    with (folder / "program.log").open("w") as log:
        for command in (["cargo", "rustc", "--release", "--manifest-path", work / "Cargo.toml", "--target-dir", work / "target",
                         "--target", ROOT / "x86_64-anyos.json", "-Zbuild-std=core,alloc",
                         "-Zbuild-std-features=compiler-builtins-mem", "--", "-C", f"link-arg=-T{ROOT}/libs/stdlib/link.ld"],
                        [ROOT / "build/buildsystem/anyelf", "bin", work / "target/x86_64-anyos/release/screensize.elf", to]):
            subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, check=True)


def fills_screen(file):
    """Whether the wallpaper reaches the last row and the last column"""
    with Image.open(file) as image:
        picture = image.convert("RGB")
    width, height = picture.size
    return all(picture.crop(edge).getbbox() for edge in ((0, height - 1, width, height), (width - 1, 0, width, height)))


def stage(args, folder):
    root, build = args.sysroot, ROOT / "build"
    modules = root / "System/Drivers/modules"
    modules.mkdir(parents=True, exist_ok=True)
    (root / "System/etc/modules.conf").write_text("")
    module = CARDS[args.card][1]
    firmware = root / "System/Drivers/firmware/amdgpu"
    if args.card == "amd":
        amd_boot.prepare(build / "amdgpu" / module, modules / module,
                         amd_boot.SETTINGS | amd_boot.NO_COPY if args.no_copy else amd_boot.SETTINGS)
        firmware.mkdir(parents=True, exist_ok=True)
        (firmware / "sienna_cichlid_dmcub.bin").write_bytes(amd_tables.display_firmware())
        (firmware / "sienna_cichlid_sdma.bin").write_bytes(amd_tables.copy_firmware())
    else:
        shutil.copy(build / "amdgpu" / module, modules / module)
    shutil.copy(build / "sysroot/System/compositor/compositor", root / "System/compositor/compositor")
    if args.sizes:
        size_program(folder, root / "System/bin/screensize")
    if args.load:
        program = root / "System/var/lxe/rootfs/opt/load"
        program.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["clang", "--target=x86_64-linux-gnu", "-static", "-nostdlib", "-ffreestanding", "-fno-stack-protector",
                        "-fno-pic", "-O1", "-I/usr/include/x86_64-linux-gnu", ROOT / "tests/drivers/amd_load.c", "-o", program], check=True)
    disk = folder / "disk.img"
    with (folder / "mkimage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader", args.bootloader,
                        "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", "4096", "--sysroot", root, "--reset"],
                       stdout=log, stderr=subprocess.STDOUT, check=True)
    (modules / module).unlink()
    shutil.rmtree(firmware, ignore_errors=True)
    return disk


def main():
    cli = linux_gui.parser()
    cli.add_argument("--card", choices=CARDS, required=True)
    cli.add_argument("--sysroot", type=Path, required=True)
    cli.add_argument("--bootloader", type=Path, required=True)
    cli.add_argument("--no-copy", action="store_true", help="start AMD's driver without the copy engine")
    cli.add_argument("--fault", help="passed to the model")
    cli.add_argument("--load", action="store_true", help="AMD: a program uses and hangs the same engine meanwhile")
    cli.add_argument("--id", help="Intel: device ID of the model, like 191b for a HD Graphics 530")
    cli.add_argument("--panel", action="store_true", help="Intel: the built-in display of a notebook")
    cli.add_argument("--replug", action="store_true", help="AMD: connect another monitor and then the first one again")
    cli.add_argument("--sizes", action="store_true", help="change the resolution while the desktop runs")
    cli.add_argument("--sleep", action="store_true", help="suspend to RAM, where the card loses its power, and wake up")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = stage(args, args.output)
    socket, told = args.output / "card.sock", args.output / "model.log"
    socket.unlink(missing_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", f"GPU/{args.card} model copies desktop {args.fault or ''}")
    with told.open("w") as log:
        model = subprocess.Popen(
            [sys.executable, "-u", ROOT / "tests/drivers" / CARDS[args.card][0], "--socket", socket,
             "--picture", args.output / "screen.png", *(["--fault", args.fault] if args.fault else []), *(["--panel"] if args.panel else []),
             *(["--id", args.id] if args.id else [])],
            stdout=log, stderr=log)

    def adjust(command):
        command = [c + ",addr=4" if c == "ahci,id=ahci0" else
                   c + ",addr=5" if c == "virtio-net-pci,netdev=n0" else c for c in command]
        return command + [
            "-device", "qemu-xhci,addr=6", "-device", "usb-tablet",
            "-machine", "q35,memory-backend=ram", "-object", "memory-backend-memfd,id=ram,size=6144M,share=on",
            "-global", "q35-pcihost.pci-hole64-size=0", "-fw_cfg", "name=opt/ovmf/X-PciMmio64Mb,string=0",
            "-device", '{"driver":"vfio-user-pci","addr":"2.0","socket":{"type":"unix","path":"%s"}}' % socket]

    def look(step):
        """The screen may change just now, so a few looks are allowed."""
        for _ in range(6):
            before, line = told.read_text().count("\npicture:"), "no answer from the model"
            model.send_signal(signal.SIGUSR1)
            for _ in range(100):
                time.sleep(.1)
                lines = told.read_text().splitlines()
                if sum(l.startswith("picture:") for l in lines) > before:
                    line = next(l for l in reversed(lines) if l.startswith(("desktop:", "picture: no")))
                    break
            if line.startswith("desktop: 0 of "):
                break
            time.sleep(.5)
        shutil.copy(args.output / "screen.png", args.output / f"{step}.png")
        if resized and args.fault in ("stop", "dead", "lose"):  # the card only knows the frame from before
            follows = f"-> {resized}\n" in (args.output / "verify.log").read_text(errors="replace").replace("\r", "")
            full = fills_screen(args.output / f"{step}.png")
            print(f"{step}: the desktop {'has' if follows else 'does not have'} the new size and "
                  f"{'fills' if full else 'does not fill'} the screen", flush=True)
            return follows and full
        print(f"{step}: {line}", flush=True)
        if args.no_copy or args.fault in ("wrong", "hang"):  # the card no longer knows the frame
            return line.startswith(("desktop: nothing", "desktop: the finished frame is gone"))
        return line.startswith("desktop: 0 of ")

    args.adjust_qemu = adjust
    good, resized = True, None
    try:
        while not socket.exists():
            linux_gui.check(model.poll() is None, "the model did not start")
            time.sleep(.05)
        keys = intel_boot.entry_keys(args.output / "verify.log",
                                     f"anyOS ({'AMD' if args.card == 'amd' else 'Intel'} 3D driver test)")
        with linux_gui.boot(args, disk, fresh=True, boot_keys=keys, qmp=args.output / "qmp") as guest:
            good &= look("login")
            if args.load:
                guest.enter("lxe run /opt/load &")
                guest.wait(rb"CLIENT load", 30)
            guest.enter("ls -la /System/bin")
            time.sleep(4)
            good &= look("scrolled")
            place = lambda x, y: ask("input-send-event", events=[
                {"type": "abs", "data": {"axis": a, "value": v * 32767 // n}} for a, v, n in (("x", x, 1919), ("y", y, 1079))])
            button = lambda down: ask("input-send-event", events=[{"type": "btn", "data": {"button": "left", "down": down}}])
            before = (args.output / "screen.png").read_bytes()
            with intel_boot.monitor_of(args.output / "qmp") as ask:
                for way in (range(60), range(60, 20, -1)):  # by the title of the terminal
                    for step in way:
                        place(860 - 9 * step, 352 + 5 * step)
                        if step == way[0]:
                            time.sleep(.3)
                            button(True)
                        time.sleep(.02)
                    button(False)
                    time.sleep(.3)
            ask = None  # closes the connection, QEMU serves only one
            time.sleep(2)
            good &= look("moved")
            linux_gui.check((args.output / "screen.png").read_bytes() != before, "the window did not move")
            if args.load:
                guest.wait(rb"CLIENT nowhere", 60)
                guest.wait(rb"CLIENT hang", 60)
                good &= look("addresses")
                guest.enter("ls -la /System/bin")
                guest.wait(rb"CLIENT result of the hang", 60)
                guest.wait(rb"CLIENT result of the hang", 60)
                good &= look("hang")
                guest.wait(rb"CLIENT PASS", 60)
            if args.sizes:
                guest.enter("screensize")
                guest.wait(rb"SIZE end", 20)
                for width, height, answer in PANEL_SIZES if args.panel else SIZES:
                    guest.enter(f"screensize {width} {height}")
                    guest.wait(rb"SIZE %dx%d answer Some\(%d\)" % (width, height, answer), 30)
                    if answer == 0:
                        size = resized = f"{width}x{height}"
                    time.sleep(4)
                    good &= look(f"size-{width}x{height}")
                    shown = [l for l in told.read_text().splitlines() if l.startswith("picture:")][-1]
                    print("   ", shown)
                    good &= shown.startswith(f"picture: {size},")
                    guest.enter("ls -la /System/bin")  # scrolls in the new size
                    time.sleep(3)
                    good &= look(f"scrolled-{width}x{height}")
            if args.replug:
                # The second one has its own size, the first one gets back what it had.
                for size in ("1280x1024", "1920x1080"):
                    for wait in (3, 6):  # off, and on again
                        model.send_signal(signal.SIGUSR2)
                        time.sleep(wait)
                    guest.enter("ls -la /System/bin")
                    time.sleep(3)
                    good &= look(f"monitor-{size}")
                    shown = [l for l in told.read_text().splitlines() if l.startswith("picture:")][-1]
                    print("   ", shown)
                    good &= shown.startswith(f"picture: {size},")
            if args.sleep:
                with intel_boot.monitor_of(args.output / "qmp") as ask:
                    for x, y, name in ((SYSTEM_MENU, 14, "menu"), (SYSTEM_MENU + 60, SLEEP, "chosen")):
                        place(x, y)
                        time.sleep(.3)
                        button(True)
                        button(False)
                        time.sleep(1)
                        look(name) if name == "menu" else None
                guest.wait(rb"\[sleep\] going to sleep", 20)
                for _ in range(200):
                    if b"suspended" in guest.send("info status"):
                        break
                    time.sleep(.1)
                else:
                    raise SystemExit("the computer did not suspend")
                time.sleep(1)
                guest.send("system_wakeup")
                guest.wait(rb"\[sleep\] awake after", 60)
                time.sleep(3)
                good &= look("awake")
                guest.key("ret")  # no password
                time.sleep(2)
                guest.enter("ls -la /System/etc")
                time.sleep(3)
                good &= look("unlocked")
            if args.fault:
                time.sleep(25)  # after 10 s the driver itself deals with a card that hangs
            guest.enter("cat /tmp/user-0/notifications.json")
            time.sleep(2)
            guest.enter("echo still here")
            time.sleep(1)
            linux_gui.check(guest.process.poll() is None, "the guest stopped")
            good &= look("end")
    finally:
        try:
            model.wait(5)  # it ends with the guest
        except subprocess.TimeoutExpired:
            model.kill()
        disk.unlink(missing_ok=True)
    text = (args.output / "verify.log").read_text(errors="replace")
    for line in re.findall(r".*(?:copying by the card|gives wrong pixels|the processor copies|stopped copying|desktop: ).*", text):
        print(line[:160])
    if not args.load:  # a card that failed is told once
        told_user = text.count('"title": "Graphics acceleration is off"')
        print("notifications:", told_user)
        good &= told_user == bool(args.fault or args.no_copy)
    # What the kernel has to say about the card
    works, wrong, stops = ("copying by the card works" in text, "gives wrong pixels" in text,
                           "stopped copying" in text)
    if args.load and stops:  # the hang holds up the desktop's copies too
        args.fault = "stop"
    good &= (works, wrong, stops) == {None: (True, False, False), "wrong": (False, True, False),
                                      "stop": (True, False, True), "dead": (True, False, True), "lose": (True, False, True),
                                      "hang": (False, False, False)}.get(
                                          args.fault, (works, wrong, stops)) if not args.no_copy else not works
    print("desktop copied by the card:", "PASS" if good else "FAIL")
    return not good


if __name__ == "__main__":
    sys.exit(main())
