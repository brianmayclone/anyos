#!/usr/bin/env python3
"""Close and reopen the software renderer under load in a disposable anyOS guest."""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
import common_base
import linux_gui
from named_buffers import stage
from run import check, guest_diagnostics


def main():
    cli = linux_gui.parser()
    cli.description = __doc__
    cli.set_defaults(build=common_base.ROOT / "current", image=None)
    cli.add_argument("--sysroot", type=Path, help="override only Libraries/libgl.so on the shared image")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = stage(args, Path(__file__).with_suffix(".rs"), "GLRestart")
    args.persistent_overlay = True
    with linux_gui.boot(args, disk, fresh=True) as guest:
        result = guest.command("glprobe")
        print(result.decode(errors="replace"))
        check(b"NATIVE_GL_RESTART_PASS" in result, "missing success marker")
        check(b"NATIVE_GL_LIMITED_DONE" in guest.log.read_bytes(), "the app with few rights did not finish")
    errors = guest_diagnostics(guest.log.read_bytes())
    check(not errors, f"guest diagnostics: {errors}")
    disk.unlink()
    print("PASS libgl closes and reopens under load")


if __name__ == "__main__":
    main()
