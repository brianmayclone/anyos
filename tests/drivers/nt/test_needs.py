#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""needs.py finds its way through the tables of drivers/nt. Needs no driver and no VM."""
import unittest

from needs import HERE, state, table

KERNEL = "ntoskrnl.exe"


class Needs(unittest.TestCase):
    def test_states(self):
        for library, name, right in (
            (KERNEL, "MmCopyMemory", "present"),
            (KERNEL, "SeExports", "present"),  # data
            (KERNEL, "ExAcquireFastMutex", "present"),  # the function of another name
            (KERNEL, "KeInvalidateAllCaches", "stub"),
            (KERNEL, "NoSuchFunction", "missing"),
            ("nosuch.sys", "MmCopyMemory", "missing"),
            ("hal.dll", "KeQueryPerformanceCounter", "present"),
            ("ksecdd.sys", "BCryptGenRandom", "present"),
        ):
            self.assertEqual(state("display", library, name)[0], right, name)

    def test_the_kind_decides(self):
        """Only display drivers reach the tables in the folder wddm"""
        self.assertEqual(state("display", KERNEL, "ExAcquireRundownProtection")[0], "present")
        self.assertEqual(state("wdf", KERNEL, "ExAcquireRundownProtection")[0], "missing")

    def test_every_name_has_an_answer(self):
        for file in ("kernel", "objects", "system", "library", "support", "rtl", "executive", "wddm/keys", "wddm/guards"):
            for names, _, _ in table(HERE / f"{file}.rs", "find"):
                for name in names or ():
                    self.assertNotEqual(state("display", KERNEL, name)[0], "missing", f"{file}: {name}")


if __name__ == "__main__":
    unittest.main()
