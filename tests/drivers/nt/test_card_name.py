#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Which card a program has to name for a run on a real card. Needs no VM."""
import unittest

from card import finished, named, shown_by

RIGHT = b'PROOF Vulkan card "RTX (x)" 10de:2b85 Vulkan 1.4\r\n'
ENGINE = b'PROOF Godot-d3d12 card "RTX (x)" of NVIDIA, 12\r\n'
PROCESSOR = b'PROOF Direct3D-12 card "llvmpipe" 10005:0000 x\r\n'
UNKNOWN = b'PROOF Direct3D-12 card "RTX" 0000:0000 x\r\n'


class Names(unittest.TestCase):
    def check(self, right, told, known=None):
        verdict = named("10DE:2b85", told, set() if known is None else known)
        self.assertEqual(verdict.startswith("CARD PASS"), right, verdict)

    def test_numbers(self):
        self.check(True, RIGHT)
        for told in (PROCESSOR, UNKNOWN, b"", RIGHT + PROCESSOR, PROCESSOR + RIGHT, RIGHT + UNKNOWN):
            self.check(False, told)

    def test_name_alone_counts_after_the_numbers(self):
        known = set()
        self.check(False, ENGINE, known)
        self.check(True, RIGHT, known)
        self.check(True, ENGINE, known)
        self.check(False, ENGINE.replace(b"RTX (x)", b"llvmpipe"), known)

    def test_libgl_names_the_card(self):
        known = set()
        named("10de:2b85", RIGHT, known)
        for right, device in ((True, "Virtio-GPU Venus (RTX (x))"), (True, "RTX (x)"), (False, "RTX"),
                              (False, "Virtio-GPU Venus (llvmpipe (LLVM 19.1.7, 256 bits))"), (False, "")):
            self.assertEqual(shown_by(device, "10de:2b85", known), right, device)
        self.assertFalse(shown_by("Virtio-GPU Venus (RTX (x))", "10de:2b85", set()))
        self.assertTrue(shown_by("anything", None, set()))


class Finished(unittest.TestCase):
    PASS, FAIL = b"PROOF Vulkan PASS\r\n", b"PROOF Vulkan FAIL main.c:71 x\r\n"
    END = b"wxe run: process 20344 exited with %d\r\n"

    def test_a_pass_and_an_end_with_0(self):
        self.assertEqual(finished(RIGHT + self.PASS + self.END % 0), [])

    def test_all_else_is_a_failure(self):
        # The first is how it was on a real card.
        for told in (RIGHT + self.END % 3, self.PASS + self.END % 3, self.END % 0, self.PASS, b"", self.FAIL + self.PASS + self.END % 0):
            self.assertIn("FAIL", finished(told)[0])

    def test_the_processor_in_place_of_the_card_is_a_failure(self):
        loaded = b"wxe loader: loaded '/drive_c/Windows/System32/%s' base=0x200010000000 size=0x1000\n"
        end = b" PASS\n" + self.END % 0
        own, card = loaded % b"wxe-vulkan.dll", loaded % b"wxe-vulkan-card.dll"
        for name in (b"Direct3D-12", b"Godot-d3d12"):
            self.assertEqual(finished(card + b"PROOF " + name + end), [])
            self.assertIn("processor", finished(card + own + b"PROOF " + name + end)[0])
            self.assertIn("processor", finished(b"err: Failed to create Vulkan device, vr -3.\nPROOF " + name + end)[0])
        # The loader of Vulkan always opens both, and the program chooses.
        self.assertEqual(finished(card + own + b"PROOF Vulkan" + end), [])


if __name__ == "__main__":
    unittest.main()
