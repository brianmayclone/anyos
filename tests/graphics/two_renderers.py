#!/usr/bin/env python3
"""Two graphics cards: who draws, and whether the pixels reach the screen (Linux/KVM, OVMF).

    python3 tests/graphics/two_renderers.py --helper FILE
    xvfb-run -a python3 tests/graphics/two_renderers.py --image FILE --output DIR

The first call builds a small program that belongs into the image as
/System/bin/cardpref. Without it the settings are not checked.

The card with the screen is QEMU's own one without 3D. The second one is a
virtual card with VirGL, which Mesa computes on the processor of the host, so no
card of the host is used. It comes after and before the screen on the bus. QEMU
cannot give one VM two cards with 3D. The choice between two such cards is
checked by tests/graphics/routing.rs and the KUnit case `two_graphics_cards`.
Look at the pictures of the settings and of GL Demo.
"""
from pathlib import Path
import os
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat")]
from PIL import Image
import linux_gui
from qmp_mouse import pointer
from run import check

SCREEN = "VGA,id=screen,addr=%s"
OTHER = "virtio-gpu-gl-pci,id=other,addr=%s"
# QEMU's window has OpenGL for the first card named here only. The slots decide
# what comes first for anyOS.
CASES = {
    "single": [SCREEN % "2.0"],
    "single-3d": ["virtio-vga-gl,id=screen,addr=2.0,xres=1024,yres=768"],
    "screen-first": [OTHER % "9.0", SCREEN % "2.0"],
    "screen-last": [OTHER % "2.0", SCREEN % "9.0"],
}


def build_helper(to):
    """card_preference.rs for the guest"""
    with tempfile.TemporaryDirectory(dir=ROOT / "build") as folder:
        work = Path(folder)
        needs = "".join(f'{name} = {{ path = "{ROOT}/libs/{path}" }}\n' for name, path in
                        [("anyos_std", "stdlib"), ("libconf_schema", "libconf_schema"), ("libgpu", "libgpu")])
        (work / "Cargo.toml").write_text(
            f'[package]\nname = "cardpref"\nversion = "0.1.0"\nedition = "2021"\n[[bin]]\nname = "cardpref"\n'
            f'path = "{ROOT}/tests/graphics/card_preference.rs"\n[dependencies]\n{needs}'
            '[profile.release]\npanic = "abort"\n[workspace]\n')
        for command in (["cargo", "rustc", "--release", "--manifest-path", work / "Cargo.toml", "--target-dir", work / "target",
                         "--target", ROOT / "x86_64-anyos.json", "-Zbuild-std=core,alloc",
                         "-Zbuild-std-features=compiler-builtins-mem", "--", "-C", f"link-arg=-T{ROOT}/libs/stdlib/link.ld"],
                        [ROOT / "build/buildsystem/anyelf", "bin", work / "target/x86_64-anyos/release/cardpref.elf", to]):
            subprocess.run(command, cwd=ROOT, check=True)


def cards(text):
    found = {}
    for line in re.findall(r"GPU \d+ [0-9a-f:.]+ [0-9a-f:]+ .*", text):
        words = line.split()
        found[words[3]] = (int(words[1]), " ".join(words[4:]).strip())
    return found


class Guest(linux_gui.Guest):
    def send(self, command):
        # Not of the card that is named first
        return super().send(command + " screen" if command.startswith("screendump ") else command)


linux_gui.Guest = Guest


def run(guest, command, timeout=60):
    return guest.command(command, timeout).decode(errors="replace")


def drawn(text, path):
    """All pixels right, and computed where they should be."""
    lines = re.findall(r"(?:Primary sphere|Ellipsoid) rays path=(\w+) .*mismatches=(\d+)", text)
    print("  ", *(f"{p}: {wrong} wrong pixels" for p, wrong in lines), sep=" ")
    check(len(lines) == 2 and all(wrong == "0" for _, wrong in lines), "wrong pixels")
    check(all((p == "Cpu") == (path == "cpu") for p, _ in lines), f"not drawn by {path}")


def settings(guest):
    """The choice under Advanced, at the end of the page, in both designs"""
    guest.enter("/Applications/Settings.app/Settings --display")
    time.sleep(8)
    with pointer(guest, guest.qmp) as mouse:
        def click(x, y):
            mouse((x, y), "left-down", "left-up")
            time.sleep(1)

        def scroll(way):
            mouse((620, 400), *[f"wheel-{way}"] * 25)
            time.sleep(1)

        scroll("down")
        guest.screenshot("folded")
        # The last line of the page is the heading that unfolds.
        with Image.open(guest.output / "verify-folded.png") as picture:
            area = picture.convert("L").crop((310, 600, 400, 690))
        lines = [y for y in range(area.height) if area.crop((0, y, area.width, y + 1)).getextrema()[1] > 150]
        check(lines, "no heading at the end of the page")
        click(340, 600 + lines[-1] - 5)
        scroll("down")
        guest.screenshot("settings-dark")
        scroll("up")
        click(401, 208)
        time.sleep(2)
        scroll("down")
        guest.screenshot("settings-light")
        # The list is: automatic, the card with 3D, the one that is gone.
        click(712, 618)
        guest.key("up")
        guest.key("ret")
        time.sleep(2)
        guest.screenshot("settings-chosen")
    guest.key("alt-f4")
    time.sleep(2)
    check("1af4:1050" in run(guest, "cardpref"), "the choice was not saved")
    states = [state for key, (_, state) in cards(run(guest, "gpuinfo --adapters")).items() if key == "1af4:1050"]
    print("  ", states)
    check("preferred" in states[0], "the kernel does not know the choice")


def exercise(guest, name):
    found = cards(run(guest, "gpuinfo --adapters"))
    print(name, found, flush=True)
    virtual = [v for k, v in found.items() if k == "1af4:1050"]
    if name == "single":
        check(not virtual and all("3D" not in s for _, s in found.values()), "a renderer out of nowhere")
        drawn(run(guest, "gpuinfo --test"), "cpu")
        return
    index, state = virtual[0]
    check("selected" in state and "3D" in state, "the card with 3D does not draw")
    check(("display" in state) == (name == "single-3d"), "the wrong card has the screen")
    drawn(run(guest, "gpuinfo --test"), "card")
    drawn(run(guest, f"gpuinfo --gpu {index} --test"), "card")
    if name == "single-3d":
        return
    other, state = next(v for k, v in found.items() if k == "1234:1111")
    check("display" in state and "selected" not in state, "the screen has moved")
    drawn(run(guest, f"gpuinfo --gpu {other} --test"), "cpu")
    # A card that is gone, as after taking it out
    text = run(guest, "cardpref 00f0 8086 191b")
    if "CARD 00f0 8086:191b" in text:
        settings(guest)
    else:
        print("   settings not checked, the image has no cardpref")
    guest.key("alt-r")
    time.sleep(3)
    guest.enter("gl demo")
    try:
        guest.wait(rb"gldemo: entering event loop", 30)
        time.sleep(3)
    finally:
        guest.screenshot("gldemo")


def main():
    cli = linux_gui.parser(output_required=False)
    cli.add_argument("--case", choices=CASES, action="append")
    cli.add_argument("--helper", type=Path, help="only build the program for the guest")
    args = cli.parse_args()
    if args.helper:
        build_helper(args.helper.resolve())
        return 0
    check(args.output, "needs --output")
    check(args.image, "needs --image")
    check(os.environ.get("DISPLAY"), "needs a screen for QEMU's window, such as that of xvfb-run")
    # Mesa draws for the VM on the processor.
    os.environ.update(LIBGL_ALWAYS_SOFTWARE="1", GALLIUM_DRIVER="llvmpipe", SDL_VIDEODRIVER="x11",
                      __GLX_VENDOR_LIBRARY_NAME="mesa")
    output, failed = args.output.resolve(), []
    for name in args.case or CASES:
        os.environ["ANYOS_VM_PREVIEW_LABEL"] = f"GPU/two cards {name}"
        args.output = output / name
        args.output.mkdir(parents=True, exist_ok=True)

        def adjust(command):
            # Slots 2 and 9 are for the cards.
            places = {"ahci,id=ahci0": ",addr=4", "virtio-net-pci,netdev=n0": ",addr=5"}
            command = [word + places.get(word, "") for word in command]
            command[command.index("-display") + 1] = "sdl,gl=on"
            command[command.index("-vga") + 1] = "none"
            return command + [word for card in CASES[name] for word in ("-device", card)]

        args.adjust_qemu = adjust
        socket = os.path.relpath(args.output / "qmp")
        try:
            with linux_gui.boot(args, args.image, fresh=True, qmp=socket) as guest:
                guest.qmp, guest.output = socket, args.output
                exercise(guest, name)
            print("PASS", name, flush=True)
        except (RuntimeError, OSError, AssertionError, StopIteration, IndexError) as why:
            print("FAIL", name, repr(why), flush=True)
            failed.append(name)
    return len(failed)


if __name__ == "__main__":
    sys.exit(main())
