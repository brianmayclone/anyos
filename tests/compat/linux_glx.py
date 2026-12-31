#!/usr/bin/env python3
"""Check Linux GLX discovery, context, readback and swap on the anyOS desktop."""
import re
import subprocess
import sys
import time

from linux_gui import BLUE, HERE, RED, boot, check, parser, stage


def setup(args):
    def prepare(root, opt):
        # Keep the identical Debian install for the VGA and VirGL checks.
        for source, target in (("linux_glx.c", "glxtest"), ("linux_glx_gpu.c", "glxgpu")):
            subprocess.run(["cc", "-O2", HERE / source, "-lGL", "-lX11",
                            "-o", opt / target], check=True)

    disk = stage(args, prepare)
    with boot(args, disk, install=True) as guest:
        guest.bootstrap()
        guest.command("lxe apt install -y libgl1 libglx-mesa0 libgl1-mesa-dri", 1200)
        guest.command("lxe ldconfig")
    return disk


def verify(guest, mode):
    start = guest.offset
    guest.enter("lxe gui /opt/glxtest" + mode)
    frame = guest.log.with_suffix(".ppm")
    try:
        for name, color in [("red", RED), ("blue", BLUE)]:
            for _ in range(160):
                with guest.log.open("rb") as stream:
                    stream.seek(start)
                    log = stream.read()
                failure = rb"LXE_GLX_ERROR|EXCEPTION:|Thread Crash Report|KERNEL PANIC|"
                check(not re.search(failure + guest.done, log), f"GLX failed, see {guest.log}")
                guest.send(f'screendump "{frame}"')
                if frame.read_bytes().count(color) >= 448 * 256 * 98 // 100:
                    guest.screenshot("glx-" + name)
                    break
                time.sleep(.25)
            else:
                guest.screenshot("glx-" + name + "-failed")
                raise TimeoutError(f"GLX {name} swap missing, see {guest.log}")
            guest.key("spc")
    finally:
        frame.unlink(missing_ok=True)
    log = guest.wait(guest.done, 30)
    launch = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", log)
    check(launch and re.search(rb"lxe exit: tid=\d+ parent=" + launch[1] + rb" code=0 ", log)
          and b"LXE_GLX_OK" in log, "GLX client did not exit successfully")
    for color in (RED, BLUE):
        for buffer in ("back", "front"):
            marker = f"GLX {buffer} buffer {color.hex()}".encode()
            check(marker in log, f"missing {buffer} readback, restage the test client")
    check(log.count(b"GLX part PASS") == 2, "copy of a part missing, restage the test client")
    if mode == " --pbuffer":
        check(b"GLX pbuffer 64x48 PASS" in log, "pbuffer check missing")
    print("PASS Linux GLX readback, red and blue swaps, key input and clean exit")


def main():
    cli = parser()
    cli.description = __doc__
    modes = cli.add_mutually_exclusive_group()
    modes.add_argument("--indirect", action="store_true", help="request an indirect GLX context")
    modes.add_argument("--cpu-fallback", action="store_true",
                       help="verify indirect GLX with the native anyOS software renderer on VGA")
    modes.add_argument("--pbuffer", action="store_true", help="also check a 64 x 48 pbuffer")
    args = cli.parse_args()
    if args.cpu_fallback and args.host_gpu:
        cli.error("--cpu-fallback requires standard VGA")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or setup(args)
    with boot(args, disk) as guest:
        if args.cpu_fallback:
            sys.path.insert(0, str(HERE.parent))
            from graphics.shared_gpu import glx
            glx(guest, None, cpu=True)
            return
        verify(guest, " --indirect" if args.indirect else " --pbuffer" if args.pbuffer else "")


if __name__ == "__main__":
    main()
