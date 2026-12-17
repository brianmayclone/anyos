#!/usr/bin/env python3
"""Check Java, native threads, GLFW and network interfaces in LXE.

The optional, user-supplied official launcher runs only in the disposable
guest. This test never supplies account details or signs in.
"""
from pathlib import Path
import re
import shutil
import subprocess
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


def prepare(opt):
    for source, output, flags in [
        ("linux_sigfault.c", "sigfault", ["-static"]),
        ("linux_interfaces.c", "ifaces", []),
        ("linux_uevents.c", "uevents", ["-l:libudev.so.1"]),
        ("linux_fbmap.c", "fbmap", []),
        ("java_graphics.c", "libgraphics.so", ["-fPIC", "-shared", "-lglfw", "-lGL"]),
    ]:
        subprocess.run(["cc", "-O2", HERE / source, *flags, "-o", opt / output], check=True)
    shutil.copyfile(HERE / "virtualmachine.java", opt / "virtualmachine.java")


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
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--launcher-deb", type=Path,
                     help="local official Minecraft.deb, enables online bootstrap observation")
    cli.add_argument("--usb-hotplug", action="store_true",
                     help="attach and detach a USB mouse during the libudev test")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    check(not (args.image and args.launcher_deb), "Use a fresh image for launcher installation")
    if args.image:
        disk = args.image
    else:
        def install_files(root, opt):
            prepare(opt)
            if args.launcher_deb:
                shutil.copyfile(args.launcher_deb, root / "launcher.deb")

        disk = stage(args, install_files)
        with boot(args, disk, install=True) as guest:
            for packages in PACKAGES:
                guest.command("lxe apt install -y " + packages, 1500)
            if args.launcher_deb:
                out = guest.command("lxe pkg install /launcher.deb")
                check(b"lxe pkg: installed" in out, "Launcher package installation failed")
            guest.enter("sync")
            time.sleep(3)
    with boot(args, disk, online=bool(args.launcher_deb)) as guest:
        if args.usb_hotplug:
            verify_hotplug(guest)
        verify(guest)
        if args.launcher_deb:
            verify_launcher(guest)


if __name__ == "__main__":
    main()
