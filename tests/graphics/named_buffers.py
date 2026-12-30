#!/usr/bin/env python3
"""Run the native libgl named-buffer probe in a disposable anyOS guest."""
import hashlib
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
import common_base
import linux_gui
from guest_probe import build_probe
from run import check, guest_diagnostics


def stage(args, source=Path(__file__).with_suffix(".rs"), app=None):
    """`app` is the name of an app that gets the probe and few rights."""
    base = args.build.resolve(strict=True)
    manifest = json.loads((base / "manifest.json").read_text())
    print("VM base", manifest["commit"], manifest["flavor"], manifest["sha256"], flush=True)
    disk = args.output / "probe.qcow2"
    check(not disk.exists(), "use a fresh output directory to preserve the previous guest")
    probe = build_probe(args.output, base / "buildsystem/anyelf", source,
                        "glprobe", libraries=("libgl_client", "dynlink"))
    files = [(probe, "/System/bin/glprobe")]
    if app:
        info = args.output / "Info.conf"
        info.write_text(f"id=com.anyos.test.{app.lower()}\nname={app}\nexec={app}\nversion=1.0\ncapabilities=dll,thread\n")
        files += [(probe, f"/Applications/{app}.app/{app}"), (info, f"/Applications/{app}.app/Info.conf")]
    if args.sysroot:
        files.append((args.sysroot / "Libraries/libgl.so", "/Libraries/libgl.so"))
    for source, target in files:
        print(target, hashlib.sha256(source.read_bytes()).hexdigest(), flush=True)
    common_base.overlay(base, disk, files)
    return disk


def main():
    cli = linux_gui.parser()
    cli.description = __doc__
    cli.set_defaults(build=common_base.ROOT / "current")
    cli.add_argument("--sysroot", type=Path, help="override only Libraries/libgl.so on the shared image")
    args = cli.parse_args()
    if args.kernel or (args.image and args.sysroot):
        cli.error("use an installed --image with glprobe for a custom kernel or complete system")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args)
    # Keep failed private overlays with their logs. Never remove a supplied image.
    args.persistent_overlay = args.image is None
    with linux_gui.boot(args, disk, fresh=True) as guest:
        result = guest.command("glprobe")
        check(b"GL profile OpenGL ES " in result, "missing software profile report")
        check(b"NATIVE_VERTEX_SLOTS_PASS" in result, "missing attribute limit check")
        check(b"NATIVE_NAMED_BUFFERS_PASS" in result, "missing libgl success marker")
    errors = guest_diagnostics(guest.log.read_bytes())
    check(not errors, f"guest diagnostics: {errors}")
    if args.image is None:
        disk.unlink()
    print("PASS native libgl named buffers")


if __name__ == "__main__":
    main()
