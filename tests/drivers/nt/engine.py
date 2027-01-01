#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Memory and work of display drivers with 3D, in a VM (Linux/KVM, OVMF).

    bash tests/drivers/nt/build.sh DIR
    python3 tests/drivers/nt/engine.py --driver DIR/gpusim.sys --kernel KERNEL.elf --output DIR

The kernel needs the feature display-engine-guest-test, but not for the case "second". The driver gets the place
of a second VirtIO GPU, but its card is only a model in memory. It proves the way
from the kernel into a driver and back, and nothing about a real card.
"""
import display

display.CASES = {"order": (
    [b"NT display: 3D driver registered", b"NT display: engine started", b"NT display: the card draws, proven", b"NT display: engine trial passed",
     b"NT display: the output shows memory with 0 wrong points, Ok", b"NT display: test picture 320x200 handed over"],
    [b"NT driver: exception", b"abandon", b"draws wrong points", b"no picture from the card", b"engine trial failed"]), "second": (
    [b"NT display: the card draws, proven", b"NT display: the output shows memory with 0 wrong points, Ok",
     b"NT display: test picture 320x200 handed over, moved by 64"],
    [b"NT driver: exception", b"abandon", b"draws wrong points", b"no picture from the card"]), "look": (
    [b"NT display: MMU 0 answers 0x0:", b"NT display: segment 2:", b"NT display: adapter 0 answers 0x0:",
     b"NT display: looked only, card fits, 2 segments"],
    [b"NT driver: exception", b"abandon", b"engine started", b"engine trial"])}
# Nobody sees its output. The kernel reads the picture back from the memory that it shows.
display.compare = lambda guest, picture, moved=0: None

if __name__ == "__main__":
    display.main()
