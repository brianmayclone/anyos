# SPDX-License-Identifier: MIT
"""Host checks of package replacement across synthetic login sessions."""
from dataclasses import replace
import unittest

from return_dialog import Dialog, Session, Installations
from test_return_dialog import A, B, TARGET, FIRST, SECOND


class ReturnCatalogTests(unittest.TestCase):
    def setUp(self):
        self.catalog = Installations()
        self.catalog.installed.update(A=A, B=B)

    def login(self, uid, generation, browser):
        return Dialog(Session(uid, generation), browser, lifetime=10,
                      clock=lambda: 0, catalog=self.catalog)

    def test_block_revokes_ready_and_starting_across_logins(self):
        warm = self.login(1000, 1, 10)
        cold = self.login(1001, 1, 11)
        warm.running["A"] = (A, 21)
        ready = warm.confirm(A, TARGET, True)
        self.assertEqual(warm.complete(10, ready, TARGET, FIRST), ("activate", A))
        self.assertTrue(warm.ready(ready, 21))
        starting = cold.confirm(A, TARGET, True)
        self.assertEqual(cold.complete(11, starting, TARGET, FIRST), ("start", A))
        other = cold.confirm(B, TARGET, True)

        self.catalog.block_package(A.package)
        self.assertEqual(self.catalog.installed["A"], A)
        self.assertNotIn(ready, warm.bindings())
        self.assertNotIn(starting, cold.bindings())
        for dialog in (warm, cold, self.login(1002, 1, 12)):
            self.assertEqual(dialog.choices(TARGET), (B,))
            self.assertIsNone(dialog.confirm(A, TARGET, True))
        self.assertIsNone(warm.take(ready, 21))
        self.assertFalse(cold.started(starting, 22))
        self.assertEqual(cold.complete(11, other, TARGET, SECOND), ("start", B))
        self.assertTrue(cold.started(other, 23))
        self.assertTrue(cold.ready(other, 23))
        self.assertEqual(cold.take(other, 23), SECOND)

    def test_logout_reaches_only_dialogs_of_that_login(self):
        first = self.login(1000, 1, 10)
        sibling = self.login(1000, 1, 11)
        other = self.login(1001, 1, 12)
        sibling.running["A"] = (A, 21)
        op = sibling.confirm(A, TARGET, True)
        sibling.complete(11, op, TARGET, FIRST)
        self.assertTrue(sibling.ready(op, 21))
        other_op = other.confirm(A, TARGET, True)
        current = self.login(1000, 2, 13)
        current_op = current.confirm(B, TARGET, True)
        first.logout()
        self.assertFalse(sibling.bindings())
        self.assertIsNone(sibling.take(op, 21))
        self.assertIsNone(sibling.confirm(B, TARGET, True))
        self.assertEqual(other.complete(12, other_op, TARGET, SECOND), ("start", A))
        first.logout()
        self.assertEqual(current.complete(13, current_op, TARGET, SECOND), ("start", B))

    def test_logout_does_not_clear_block_or_restore_old_generation(self):
        former = self.login(1000, 1, 10)
        selected = former.confirm(A, TARGET, True)
        self.assertIsNotNone(selected)
        self.catalog.block_package(A.package)
        former.logout()
        current = self.login(1000, 2, 11)
        targets = [(A.app, A.label, TARGET)]
        self.assertFalse(self.catalog.publish_install(A.package, A.generation, targets))
        self.assertEqual(current.choices(TARGET), (B,))
        self.assertTrue(self.catalog.publish_install(A.package, "2", targets))
        fresh = replace(A, generation="2")
        self.assertCountEqual(current.choices(TARGET), (fresh, B))
        self.assertIsNone(current.confirm(A, TARGET, True))
        self.assertIsNone(former.complete(10, selected, TARGET, FIRST))
        op = current.confirm(fresh, TARGET, True)
        self.assertEqual(current.complete(11, op, TARGET, FIRST), ("start", fresh))


if __name__ == "__main__":
    unittest.main()
