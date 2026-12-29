#!/usr/bin/env python3
"""Check vtest negotiation and texture readback in a software VirGL guest."""
import hashlib
import json
import os
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
import common_base
import linux_gui
from guest_probe import build_probe
from run import check, guest_diagnostics


def software_card(cmd):
    display = cmd.index("-display") + 1
    card = cmd.index("-device") + 1
    check(cmd[display] == "none" and cmd[card] == "virtio-vga,xres=1024,yres=768",
          "unexpected guest graphics configuration")
    cmd[display] = "sdl,gl=on"
    cmd[card] = "virtio-vga-gl,xres=1024,yres=768"
    return cmd


def main():
    cli = linux_gui.parser()
    cli.description = __doc__
    cli.set_defaults(build=common_base.ROOT / "current")
    args = cli.parse_args()
    if args.image or args.kernel or args.host_gpu:
        cli.error("use --build with a shared baseline and software graphics")
    base = args.build.resolve(strict=True)
    manifest = json.loads((base / "manifest.json").read_text())
    print("VM base", manifest["commit"], manifest["flavor"], manifest["sha256"], flush=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.output / "probe.qcow2"
    check(not disk.exists() and not (args.output / "verify.log").exists(),
          "use a fresh output directory to preserve previous results")
    probe = build_probe(args.output, base / "buildsystem/anyelf", Path(__file__).with_suffix(".rs"),
                        "vcaps", libraries=("libvirpipe", "libsyscall"))
    print("vcaps SHA256", hashlib.sha256(probe.read_bytes()).hexdigest(), flush=True)
    common_base.overlay(base, disk, [(probe, "/System/bin/vcaps")])
    args.persistent_overlay = True
    args.adjust_qemu = software_card
    os.environ.update(GUEST_SCREEN="1024x768", SDL_VIDEODRIVER="offscreen",
                      EGL_PLATFORM="surfaceless", LIBGL_ALWAYS_SOFTWARE="1",
                      GALLIUM_DRIVER="llvmpipe", MESA_SHADER_CACHE_DISABLE="true",
                      __EGL_VENDOR_LIBRARY_FILENAMES="/usr/share/glvnd/egl_vendor.d/50_mesa.json")
    with linux_gui.boot(args, disk, fresh=True) as guest:
        result = guest.command("vcaps")
        for line in result.splitlines():
            if b"VIRPIPE" in line:
                print(line.decode(errors="replace"))
        check(b"VIRPIPE_PIXELS_PASS " in result, "missing texture verification")
        check(b"VIRPIPE_FRAME_PASS " in result, "missing full frame verification")
        check(b"VIRPIPE_CAPS_PASS " in result, "missing capset verification")
    errors = guest_diagnostics(guest.log.read_bytes())
    check(not errors, f"guest diagnostics: {errors}")
    disk.unlink()
    print("PASS software VirGL vtest")


if __name__ == "__main__":
    main()
