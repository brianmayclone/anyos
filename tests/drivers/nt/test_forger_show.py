# SPDX-License-Identifier: MIT
"""Each Forger turn needs its own timing, renderer, completion and exit."""
from pathlib import Path
from types import SimpleNamespace
import card

line = "wxe run /system/bin/proof-forger.exe C:/forger/Forger.exe 20 10"
loaded = b"wxe loader: loaded '/drivers/vendor.dll' base=0x1\n"
timing = b"PROOF Forger speed: median 41 pictures per second (33 to 52), slowest picture 67 ms, 14 reports\n"
proof = (loaded + b"PROOF Forger graphics Virtio-GPU Venus (A)\n"
         + b'PROOF Forger card "Virtio-GPU Venus (A)" OpenGL\n' + timing
         + b"PROOF Forger PASS\nwxe run: process 9 exited with 0\n")


def check(turn, device="10de:2b85"):
    args = SimpleNamespace(vulkan_driver=Path("vendor.dll"), expect=device, rehearse=False)
    known = set()
    vulkan = loaded + b'PROOF Vulkan card "A" ' + device.encode() + b' Vulkan 1.4\n'
    assert not card.drawn_by_card(vulkan, vulkan, "wxe run vulkan.exe", args, known)
    return card.drawn_by_card(turn, vulkan + proof + turn, line, args, known)


assert not check(proof)
assert not check(proof, "1002:1234")
for missing in (loaded, timing, b"PROOF Forger card", b"PROOF Forger PASS", b"exited with 0"):
    assert check(proof.replace(missing, b"")), missing
for old, new in [(b"PASS", b"FAIL"), (b"(A)", b"(llvmpipe)"), (b"14 reports", b"0 reports"),
                 (b"67 ms", b"0 ms"), (b"41 pictures", b"0 pictures"), (b"with 0", b"with 12")]:
    assert check(proof.replace(old, new)), old
assert check(proof + b"PROOF Forger FAIL\n")

# Loading the renderer libraries alone says nothing about the selected device.
assert check(proof.replace(b"graphics Virtio-GPU Venus (A)", b"graphics llvmpipe (LLVM)"))
for failure in (b"compositor: GPU fallback", b"GPU draw failed", b"GPU picture failed, using software"):
    assert check(proof + failure)

assert not check(b"loader: loaded '/drivers/wxe-vulkan.dll' base=0x1\n" + proof)
assert check(proof.replace(b"Virtio-GPU Venus (A)", b"llvmpipe (LLVM)"))
print("Forger desktop turn checks passed")
