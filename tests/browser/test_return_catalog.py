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

    def test_sibling_cannot_start_twice_or_adopt_a_new_instance(self):
        first = self.login(1000, 1, 10)
        sibling = self.login(1000, 1, 11)
        launch = first.confirm(B, TARGET, True)
        competing = sibling.confirm(B, TARGET, True)
        stale = sibling.confirm(B, TARGET, True)
        self.assertEqual(first.complete(10, launch, TARGET, FIRST), ("start", B))
        self.assertIsNone(sibling.complete(11, competing, TARGET, SECOND))
        self.assertTrue(first.started(launch, 22))
        self.assertEqual(sibling.running["B"], (B, 22))
        self.assertIsNone(sibling.complete(11, stale, TARGET, SECOND))
        fresh = sibling.confirm(B, TARGET, True)
        self.assertEqual(sibling.complete(11, fresh, TARGET, SECOND), ("activate", B))

    def test_sibling_can_start_after_cancel_or_expiry(self):
        for reason in ("cancel", "expiry"):
            with self.subTest(reason=reason):
                catalog = Installations()
                catalog.installed[B.app] = B
                tick = 0

                def browser(number):
                    return Dialog(Session(1000, 1), number, catalog=catalog,
                                  lifetime=10, clock=lambda: tick)

                first, sibling = browser(10), browser(11)
                old = first.confirm(B, TARGET, True)
                self.assertEqual(first.complete(10, old, TARGET, FIRST), ("start", B))
                tick = 5
                new = sibling.confirm(B, TARGET, True)
                if reason == "cancel":
                    first.cancel(old)
                else:
                    tick = 10
                self.assertEqual(sibling.complete(11, new, TARGET, SECOND), ("start", B))
                self.assertFalse(first.started(old, 22))
                self.assertTrue(sibling.started(new, 23))
                self.assertTrue(sibling.ready(new, 23))
                self.assertEqual(sibling.take(new, 23), SECOND)

    def test_same_receiver_keeps_each_dialogs_result_separate(self):
        first = self.login(1000, 1, 10)
        sibling = self.login(1000, 1, 11)
        first.running["B"] = (B, 22)
        one = first.confirm(B, TARGET, True)
        two = sibling.confirm(B, TARGET, True)
        self.assertEqual(first.complete(10, one, TARGET, FIRST), ("activate", B))
        self.assertEqual(sibling.complete(11, two, TARGET, SECOND), ("activate", B))
        self.assertTrue(first.ready(one, 22))
        self.assertTrue(sibling.ready(two, 22))
        self.assertIsNone(first.take(two, 22))
        self.assertIsNone(sibling.take(one, 22))
        self.assertEqual(sibling.take(two, 22), SECOND)
        self.assertIsNone(sibling.take(two, 22))
        self.assertEqual(first.take(one, 22), FIRST)
        self.assertIsNone(first.take(one, 22))

    def test_different_users_can_start_b_independently(self):
        first = self.login(1000, 1, 10)
        other = self.login(1001, 1, 11)
        one = first.confirm(B, TARGET, True)
        two = other.confirm(B, TARGET, True)
        self.assertEqual(first.complete(10, one, TARGET, FIRST), ("start", B))
        self.assertEqual(other.complete(11, two, TARGET, SECOND), ("start", B))
        self.assertTrue(first.started(one, 22))
        self.assertTrue(other.started(two, 23))
        self.assertEqual(first.running["B"], (B, 22))
        self.assertEqual(other.running["B"], (B, 23))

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
        self.assertFalse(sibling.running)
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
