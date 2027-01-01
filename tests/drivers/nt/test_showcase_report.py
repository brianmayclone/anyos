"""The report about a long run is green for a good one and red for each single fault."""
import unittest

from showcase_report import report

CARD = 'Virtio-GPU Venus (Card 9)'
PROOF = 'PROOF {0} card "' + CARD + '" 10de:1 x\nPROOF {0} speed: 300.0 pictures per second in the window, 9 in 3.0 s\n' \
        'PROOF {0} longest picture 21.5 ms\nPROOF {0} PASS\nwxe run: process 7 exited with 0\n'
RATE = "700 frames in 5.0 seconds = 140.0 FPS\nlongest picture 30 ms\n"
METAL = f'MXE Metal: Venus device "{CARD}"\n'
SAID = [
    ("/System/bin/wxe", PROOF.format("Vulkan") + 'PROOF Vulkan device 2 "llvmpipe (LLVM)" 10005:0000 kind 4\n'),
    ("/System/bin/wxe", PROOF.format("OpenGL")), ("/System/bin/wxe", PROOF.format("Direct3D-11")),
    ("/System/bin/wxe", PROOF.format("Direct3D-12")), ("/System/bin/wxe", PROOF.format("Godot-vulkan")),
    ("/System/bin/lxe", f"[1] lxe linux execve: tid=3 linux='/usr/bin/glxgears' x\nGL_RENDERER   = zink ({CARD})\n" + RATE),
    ("/System/bin/mxe", METAL + f'MXE_CARD name="{CARD}" pixel=ff compute=9 failures=0\n' + RATE),
    ("/System/bin/mxe", METAL + "Shotcut\n" + RATE),
    ("/Applications/Forger.app", "forger: ready\n[forger/fps] t=1ms frames=60 fps=60 hw=1 game=1 size=8x6 worst=20 runs=0\n"),
]
PHOTO = "DESKTOP_PNG saved /System/var/desktop-1.png 1920x1080 card=true bdf=0100 pci=10de:2b85 surface=true glass=true\n"
FREE = "Mem:      8355324 KiB   856764 KiB  {} KiB\n"


def run(said=SAID, free=7400000, more=""):
    text = "[2] spawn: '/System/bin/wxe' -> T9 (a service, flat)\n"
    text += '[9] NT display: started, 4 pictures\nstatus: Some(["Card 9", "running"])\ncompositor: Vulkan 2D pixel test passed\n'
    text += PHOTO + FREE.format(7440000)
    for n, (path, words) in enumerate(said * 4):
        text += f"[{n * 60000 + 1000}] spawn: '{path}' -> T{n + 50} (flat)\n{words}[{n * 60000 + 59000}] lxe exit: tid={n + 50} parent=2 code=0 w\n"
    return (text + more + FREE.format(free)).encode()


def changed(number, old, new):
    path, words = SAID[number]
    assert old in words
    return run(SAID[:number] + [(path, words.replace(old, new))] + SAID[number + 1:])


class Report(unittest.TestCase):
    def red(self, log, why, **how):
        lines, good = report(log, **how)
        self.assertFalse(good, why)
        self.assertIn(why, "\n".join(l for l in lines if l.startswith("FAIL")))

    def test_good(self):
        lines, good = report(run())
        self.assertTrue(good, "\n".join(lines))

    def test_kernel_writes_into_a_line(self):
        log = changed(0, "Vulkan speed: 300.0", "Vulkan [77] lxe exit: tid=999 parent=0 code=0 w\nspeed: 300.0")
        self.assertTrue(report(log)[1])

    def test_processor(self):
        self.red(run(more="compositor: GPU fallback, frame waited 900 ms\n"), "PROCESSOR")
        self.red(run(more="compositor: GPU draw failed, reverting to CPU\n"), "PROCESSOR")
        self.red(run().replace(b"compositor: Vulkan 2D", b"compositor: no"), "DESKTOP")
        self.red(run().replace(PHOTO.encode(), b""), "no picture of it")
        self.red(run().replace(PHOTO.encode(), b"DESKTOP_PNG saved /System/var/desktop-1.png 1920"), "no picture of it")
        for part in "card", "surface", "glass":
            self.red(run().replace(f"{part}=true".encode(), f"{part}=false".encode()), "no picture of it")
        self.red(run(more=PHOTO.replace("card=true", "card=false")), "did not draw a picture")
        late = "compositor: late GPU reply discarded after 900 ms\ncompositor: GPU resumed after late reply\n"
        self.assertIn("late pictures of the desktop: 1,", "\n".join(report(run(more=late))[0]))
        self.red(changed(3, CARD, "llvmpipe (LLVM 19)"), "d3d12 at 181 s: the processor drew")
        self.red(changed(5, f"zink ({CARD})", "llvmpipe"), "lxe at 301 s: the processor drew")
        self.red(changed(6, f'device "{CARD}"', 'device "llvmpipe"'), "metal at 361 s: the processor drew")
        self.red(changed(8, "hw=1", "hw=0"), "forger at 481 s: the processor drew")
        self.red(changed(1, CARD, "Card 8"), "another card")

    def test_card_error(self):
        self.red(run(more="[5] NT display: event log text Resetting TDR occurred on GPUID:8\n"), "CARD ERROR")
        self.red(run(more="[5] NT display: card reports 9, [0]\n"), "CARD ERROR")
        self.assertTrue(report(run(more="[5] NT display: card reports 1, [0]\n"))[1])
        self.red(run(more="[5] NT display: started, 4 pictures\n"), "started again")

    def test_programs(self):
        self.red(run(SAID[:3] + SAID[4:]), "d3d12: never ran")
        self.red(changed(2, "PASS", "FAIL main.c:74"), "did not pass")
        self.red(changed(2, "exited with 0", "exited with 1"), "ended with an error")
        self.red(changed(0, "longest picture 21.5 ms", ""), "no longest picture")
        self.red(changed(6, RATE, ""), "no pictures per second")
        self.assertTrue(report(run(SAID[:1] * 9), only=["vulkan"])[1])

    def test_time_and_memory(self):
        self.red(run(SAID), "TIME", minutes=60)
        self.red(run(free=7000000), "MEMORY")
        self.red(b"", "never ran")


if __name__ == "__main__":
    unittest.main()
