#!/usr/bin/env python3
"""Check Java, native threads, GLFW and network interfaces in LXE.

The optional, user-supplied official launcher runs only in the disposable
guest. This test never supplies account details or signs in.
"""
from pathlib import Path
import shutil
import subprocess
import time

from linux_gui import boot, parser, stage
from run import check

HERE = Path(__file__).resolve().parent
PACKAGES = (
    "base-files libc-bin coreutils dash bash default-jre libgtk-3-0 libnspr4 "
    "libnss3 libxss1 libxtst6 libx11-xcb1 libgbm1 libasound2 wget libcurl4 "
    "fontconfig fonts-dejavu-core ca-certificates libgl1-mesa-dri libglx-mesa0 libglfw3"
)


def prepare(opt):
    for source, output, flags in [
        ("linux_sigfault.c", "sigfault", ["-static"]),
        ("linux_interfaces.c", "ifaces", []),
        ("java_graphics.c", "libgraphics.so", ["-fPIC", "-shared", "-lglfw", "-lGL"]),
    ]:
        subprocess.run(["cc", "-O2", HERE / source, *flags, "-o", opt / output], check=True)
    shutil.copyfile(HERE / "virtualmachine.java", opt / "virtualmachine.java")


def verify(guest):
    for path, marker in [
        ("/opt/sigfault", b"LXE_SIGFAULT_OK"),
        ("/opt/ifaces", b"LXE_INTERFACES_OK"),
        ("/usr/bin/java -version", b"OpenJDK 64-Bit Server VM"),
    ]:
        out = guest.command("lxe run --user " + path)
        check(marker in out, f"missing {marker!r}")
    out = guest.command("lxe gui --user /usr/bin/java /opt/virtualmachine.java gl")
    check(b"LXE_JAVA_OK" in out and b"LXE_JAVA_GL_OK" in out, "JVM or GL readback failed")
    for line in out.splitlines():
        if line.startswith((b"Java GL ", b"GLFW vulkan")):
            print(line.decode("utf-8", "replace"))
    print("PASS synchronous Linux faults, network interfaces, Java and GLFW")


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--launcher-deb", type=Path,
                     help="local official Minecraft.deb, enables online bootstrap observation")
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
            guest.command("lxe apt install -y " + PACKAGES, 1500)
            if args.launcher_deb:
                out = guest.command("lxe pkg install /launcher.deb")
                check(b"lxe pkg: installed" in out, "Launcher package installation failed")
            guest.enter("sync")
            time.sleep(3)
    with boot(args, disk, online=bool(args.launcher_deb)) as guest:
        verify(guest)
        if args.launcher_deb:
            guest.enter("lxe gui --user /usr/bin/minecraft-launcher")
            try:
                guest.wait(rb"\.minecraft/staging/", 90)
                print("PASS official launcher started the update download")
                time.sleep(60)
            finally:
                guest.screenshot("launcher")
            print("Inspect the launcher screenshot separately. Sign-in is manual.")


if __name__ == "__main__":
    main()
