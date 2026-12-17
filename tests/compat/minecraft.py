#!/usr/bin/env python3
"""Check Java, native threads, GLFW and network interfaces in LXE.

The optional, user-supplied official launcher runs only in the disposable
guest. This test never supplies account details or signs in.
"""
from copy import copy
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from linux_gui import boot, parser, stage
from run import check

HERE = Path(__file__).resolve().parent
PACKAGES = (
    "base-files libc-bin coreutils dash bash default-jre libgtk-3-0 libnspr4 "
    "libnss3 libxss1 libxtst6 libx11-xcb1 libgbm1 libasound2 wget libcurl4 "
    "fontconfig fonts-dejavu-core ca-certificates libopengl0 libgl1-mesa-dri libglx-mesa0",
    "libegl1 libsecret-1-0 hostname libvulkan1 mesa-vulkan-drivers libglfw3 libudev1",
)


def prepare(opt, openal=False):
    for source, output, flags in [
        ("linux_sigfault.c", "sigfault", ["-static"]),
        ("linux_interfaces.c", "ifaces", []),
        ("linux_uevents.c", "uevents", ["-l:libudev.so.1"]),
        ("linux_fbmap.c", "fbmap", []),
        ("linux_glfw_input.c", "controls", ["-lglfw", "-lm"]),
        ("java_graphics.c", "libgraphics.so", ["-fPIC", "-shared", "-lglfw", "-lGL"]),
    ]:
        subprocess.run(["cc", "-O2", HERE / source, *flags, "-o", opt / output], check=True)
    shutil.copyfile(HERE / "virtualmachine.java", opt / "virtualmachine.java")
    if openal:
        subprocess.run(["cc", "-O2", HERE / "linux_openal.c", "-lopenal", "-lm",
                        "-o", opt / "openal"], check=True)


def verify_controls(args, disk):
    """Exercise GLFW input on the standard 1024 x 768 desktop without a game."""
    from qmp_mouse import pointer

    controls = copy(args)
    controls.host_gpu = None
    controls.output = args.output / "controls"
    controls.output.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(controls, disk, qmp=qmp) as guest:
            guest.enter("lxe gui --user /opt/controls")
            guest.wait(b"GLFW_CONTROLS_READY", 30)
            with pointer(guest, qmp) as mouse:
                # Move past both edges of the centered window and back.
                mouse((510, 385), (530, 398), (470, 370), (555, 420),
                      (782, 585), (890, 678), (536, 390))
                guest.key("w")
                mouse("left-down", "left-up", "right-down", "right-up")
                # Open Run while W is still held. GLFW must release it on blur.
                guest.send("sendkey w-alt-r 270")
                guest.wait(b"GLFW_FOCUS_OUT", 10)
                time.sleep(1)
                guest.key("esc")
                time.sleep(.5)
                # Click below Run's bounds if its close animation is pending.
                mouse((515, 480), "left-down", "left-up")
                guest.wait(b"GLFW_FOCUS_IN", 10)
                mouse((530, 394), (470, 373), (566, 398))
                guest.key("w")
            result = guest.wait(guest.done, 25)
            check(b"LXE_GLFW_CONTROLS_OK" in result,
                  "GLFW input, cursor capture or focus recovery failed")
    print("PASS GLFW movement, buttons, disabled cursor, held-key release and refocus")


def verify_openal(args, disk):
    """Keep the AC'97 capture in a dedicated, offline guest before any launcher use."""
    from audacity import RATE, frequency, read_pcm

    audio = copy(args)
    audio.host_gpu = None
    audio.output = args.output / "openal"
    audio.output.mkdir(exist_ok=True)
    audio.audio_capture = audio.output / "playback.wav"
    with boot(audio, disk) as guest:
        result = guest.command("lxe run --user /opt/openal")
        check(b"OpenAL renderer: OpenAL Soft" in result and b"LXE_OPENAL_OK" in result,
              "OpenAL Soft did not complete playback")
        time.sleep(1)
    samples = read_pcm(audio.audio_capture, 2)
    start = next((i for i, sample in enumerate(samples) if abs(sample) > 500), None)
    check(start is not None, "silent OpenAL output")
    for offset, hz in ((RATE // 4, 440), (7 * RATE // 4, 660)):
        pos = start + offset
        frequency(samples[pos:pos + RATE], hz)
    print("PASS OpenAL Soft through the default audio device and AC'97")


def interactive(args, disk):
    """Give the local user a disposable desktop with no test monitor or recording."""
    check(disk.is_file(), "Missing anyOS test image")
    gpu = "VGA" if args.software else "virtio-vga-gl"
    display = "gtk,gl=off" if args.software else "gtk,gl=on"
    image = str(disk.resolve()).replace(",", ",,")
    firmware = str(Path(args.ovmf).resolve()).replace(",", ",,")
    print("Open Minecraft Launcher in Applications. Closing the VM discards all "
          "session changes, including downloaded files and saved worlds.", flush=True)
    subprocess.run([
        args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "6144",
        "-display", display, "-vga", "none", "-device", f"{gpu},xres=1440,yres=900",
        "-drive", f"if=pflash,readonly=on,format=raw,file={firmware}",
        "-drive", f"if=none,id=os,format=raw,file={image},snapshot=on",
        "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
        "-audiodev", f"{args.audio_backend},id=pcm,in.voices=0,out.frequency=48000",
        "-device", "AC97,audiodev=pcm", "-nic", "user,model=virtio-net-pci",
        "-serial", "none", "-monitor", "none", "-parallel", "none", "-no-reboot",
    ], check=True)


def verify_hotplug(guest):
    """Compare native USB registration and removal via two Linux listeners."""
    guest.enter("lxe run --user /opt/uevents hotplug")
    guest.wait(b"LXE_UEVENT_READY", 20)
    guest.send("device_add usb-mouse,bus=usbx.0,id=plug")
    guest.wait(b"LXE_UEVENT_add", 15)
    guest.send("device_del plug")
    out = guest.wait(guest.done, 20)
    check(b"LXE_UEVENT_remove" in out and b"LXE_UEVENT_OK" in out,
          "Linux device monitors did not agree on the USB change")
    print("PASS xHCI USB registration and removal via libudev and netlink")
    time.sleep(.65)


def verify(guest):
    for path, marker in [
        ("/opt/sigfault", b"LXE_SIGFAULT_OK"),
        ("/opt/ifaces", b"LXE_INTERFACES_OK"),
        ("/opt/uevents", b"LXE_UEVENT_OK"),
        ("/opt/fbmap", b"LXE_FBMAP_OK"),
        ("/usr/bin/java -version", b"OpenJDK 64-Bit Server VM"),
    ]:
        out = guest.command("lxe run --user " + path)
        check(marker in out, f"missing {marker!r}")
    out = guest.command("lxe gui --user /usr/bin/java /opt/virtualmachine.java gl")
    check(b"LXE_JAVA_OK" in out and b"LXE_JAVA_GL_OK" in out, "JVM or GL readback failed")
    check(out.count(b"Java GL renderer:") == 2, "GLFW did not reconnect")
    check(out.count(b"GLFW vulkan loader and ICD: 1") == 2, "GLFW could not find a Vulkan ICD")
    for line in out.splitlines():
        if line.startswith((b"Java GL ", b"GLFW vulkan")):
            print(line.decode("utf-8", "replace"))
    print("PASS synchronous Linux faults, network interfaces, libudev, fbdev, Java and GLFW")


def verify_launcher(guest):
    """Observe the original updater handing off to the downloaded client."""
    guest.enter("lxe gui --user /usr/bin/minecraft-launcher")
    failed = rb"error while loading shared libraries|lxe gui: application exited|MessageBox\(Minecraft Launcher\): Unable"
    try:
        for marker, description, timeout in [
            (rb"\.minecraft/staging/", "official update download", 120),
            (rb"execve: [^\r\n]*\.minecraft/launcher/minecraft-launcher", "updated executable", 360),
            (rb"\.minecraft/launcher_log\.txt size=[1-9]", "updated launcher startup", 120),
        ]:
            output = guest.wait(marker + b"|" + failed, timeout)
            check(re.search(marker, output), f"Failed during {description}. Check the guest log.")
            print("PASS", description)
        # A first launch can require additional runtime and artwork downloads.
        time.sleep(90)
    finally:
        guest.screenshot("launcher")
    # Move focus only. Never activate a link or submit account information.
    guest.key("shift-tab")
    time.sleep(2)
    guest.screenshot("launcher-keyboard")
    guest.key("tab")
    print("Inspect the launcher and keyboard focus screenshots. Sign-in is manual.")


def main():
    cli = parser(output_required=False)
    cli.description = __doc__
    cli.add_argument("--launcher-deb", type=Path,
                     help="local official Minecraft.deb, enables online bootstrap observation")
    cli.add_argument("--usb-hotplug", action="store_true",
                     help="attach and detach a USB mouse during the libudev test")
    cli.add_argument("--openal", action="store_true",
                     help="verify OpenAL Soft in a separate offline audio test")
    cli.add_argument("--controls", action="store_true",
                     help="verify GLFW controls in a separate offline guest")
    cli.add_argument("--interactive", action="store_true",
                     help="open a private GTK desktop snapshot for a manual play test")
    cli.add_argument("--software", action="store_true",
                     help="use standard VGA for the interactive desktop")
    cli.add_argument("--audio-backend", choices=("pipewire", "pa", "alsa", "sdl"),
                     default="sdl", help="host playback backend for the interactive desktop")
    args = cli.parse_args()
    if args.interactive:
        if not (args.image or args.launcher_deb):
            cli.error("--interactive requires an installed --image or --launcher-deb")
        if args.openal or args.controls or args.usb_hotplug or args.host_gpu:
            cli.error("Use --interactive separately from the automated checks")
    elif args.software:
        cli.error("--software applies to the interactive desktop")
    if args.image and args.launcher_deb:
        cli.error("Use a fresh image for launcher installation")
    if args.interactive and args.image:
        return interactive(args, args.image)
    if not args.output:
        cli.error("--output is required for installation and automated checks")
    args.output = args.output.resolve()
    args.output.mkdir(mode=0o700, parents=True, exist_ok=True)
    if args.image:
        disk = args.image
    else:
        if args.launcher_deb:
            args.image_size = 12288

        def install_files(root, opt):
            if not args.interactive:
                prepare(opt, args.openal)
            if args.launcher_deb:
                shutil.copyfile(args.launcher_deb, root / "launcher.deb")

        disk = stage(args, install_files)
        with boot(args, disk, install=True) as guest:
            for packages in PACKAGES:
                guest.command("lxe apt install -y " + packages, 1500)
            if args.openal:
                guest.command("lxe apt install -y libopenal1", 1500)
            if args.launcher_deb:
                out = guest.command("lxe pkg install /launcher.deb")
                check(b"lxe pkg: installed" in out, "Launcher package installation failed")
            guest.command("sync")
    if args.interactive:
        return interactive(args, disk)
    if args.openal:
        verify_openal(args, disk)
    if args.controls:
        verify_controls(args, disk)
    with boot(args, disk, online=bool(args.launcher_deb)) as guest:
        if args.usb_hotplug:
            verify_hotplug(guest)
        verify(guest)
        if args.launcher_deb:
            verify_launcher(guest)


if __name__ == "__main__":
    main()
