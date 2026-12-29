# SPDX-License-Identifier: MIT
"""Host checks of a single decision against the displayed recipients."""
from dataclasses import replace
import unittest

from return_dialog import Dialog, Session, Installations
from test_return_dialog import A, B, TARGET


class ReturnPickerTests(unittest.TestCase):
    def setUp(self):
        self.catalog = Installations()
        self.b = replace(B, label=A.label)
        self.catalog.installed.update(A=A, B=self.b)
        self.dialog = Dialog(Session(1000, 1), 10, lifetime=10,
                             clock=lambda: 0, catalog=self.catalog)

    def test_equal_labels_keep_distinct_public_identities(self):
        rows = self.dialog.picker(TARGET).rows
        self.assertIsInstance(rows, tuple)
        self.assertEqual([(r.app, r.label, r.package) for r in rows],
                         [(A.app, A.label, A.package), (B.app, A.label, B.package)])
        for row in rows:
            self.assertFalse(hasattr(row, "generation"))
            self.assertFalse(hasattr(row, "target"))
            with self.assertRaises(AttributeError):
                row.label = "changed"

    def test_parallel_pickers_keep_their_own_order(self):
        first = self.dialog.picker(TARGET)
        installed = self.catalog.installed
        installed["A"] = installed.pop("A")
        second = self.dialog.picker(TARGET)
        self.assertEqual(first.rows[0].app, "A")
        self.assertEqual(second.rows[0].app, "B")
        b = second.decide(0, True)
        a = first.decide(0, True)
        self.assertIsNotNone(a)
        self.assertIsNotNone(b)
        self.assertNotEqual(a, b)
        self.assertIsNone(first.decide(1, True))
        self.assertEqual(self.dialog.bindings(), {a: (A, None), b: (self.b, None)})

    def test_declined_choice_cannot_be_retried(self):
        picker = self.dialog.picker(TARGET)
        self.assertIsNone(picker.decide(0, False))
        self.assertIsNone(picker.decide(1, True))
        self.assertFalse(self.dialog.bindings())

    def test_reinstall_does_not_substitute_either_recipient(self):
        picker = self.dialog.picker(TARGET)
        self.catalog.block_package(A.package)
        self.assertTrue(self.catalog.publish_install(A.package, "2", [(A.app, A.label, TARGET)]))
        self.assertIsNone(picker.decide(0, True))
        self.assertIsNone(picker.decide(1, True))
        self.assertFalse(self.dialog.bindings())

    def test_invalid_index_ends_the_decision(self):
        for index in (-1, 2, True, 0.0, "0", None):
            with self.subTest(index=index):
                picker = self.dialog.picker(TARGET)
                self.assertIsNone(picker.decide(index, True))
                self.assertIsNone(picker.decide(0, True))
                self.assertFalse(self.dialog.bindings())

    def test_logout_invalidates_visible_picker(self):
        picker = self.dialog.picker(TARGET)
        self.dialog.logout()
        self.assertEqual(picker.rows, ())
        self.assertIsNone(picker.decide(0, True))
        self.assertFalse(self.dialog.bindings())


if __name__ == "__main__":
    unittest.main()
