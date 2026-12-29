"""Synthetic host checks of the session dialog model. No browser or guest."""
import unittest

from return_dialog import Dialog, Installations, Install, Session


TARGET = "sample://app/return"
A = Install("sample.a", "A", "1", "Reader A", TARGET)
B = Install("sample.b", "B", "1", "Reader B", TARGET)
FIRST = b"value=one%2Btwo&item=1&item=2"
SECOND = b"value=three+four"


class ReturnDialogTests(unittest.TestCase):
    def setUp(self):
        self.tick = 100
        self.dialog = Dialog(Session(1000, 1), 10, catalog=Installations(),
                             lifetime=10, clock=lambda: self.tick)
        self.dialog.catalog.installed.update(A=A, B=B)
        self.dialog.running["A"] = (A, 21)

    def test_same_destination_reverse_completion(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        b = d.confirm(B, TARGET, True)
        self.assertNotEqual(a, b)
        self.assertEqual(d.complete(10, b, TARGET, SECOND), ("start", B))
        self.assertTrue(d.started(b, 22))
        self.assertEqual(d.complete(10, a, TARGET, FIRST), ("activate", A))
        self.assertTrue(d.ready(b, 22))
        self.assertTrue(d.ready(a, 21))
        self.assertEqual(d.take(b, 22), SECOND)
        self.assertEqual(d.take(a, 21), FIRST)
        self.assertIsNone(d.take(a, 21))
        self.assertIsNone(d.complete(10, b, TARGET, SECOND))

    def test_approval_is_per_choice(self):
        d = self.dialog
        self.assertIsNone(d.confirm(A, TARGET, False))
        b = d.confirm(B, TARGET, True)
        self.assertIsNone(d.confirm(B, TARGET, False))
        self.assertEqual(d.complete(10, b, TARGET, SECOND), ("start", B))
        self.assertEqual(d.running, {"A": (A, 21)})

    def test_foreign_browser_and_wrong_destination(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        self.assertIsNone(d.complete(11, a, TARGET, FIRST))
        b = d.confirm(B, TARGET, True)
        self.assertIsNone(d.complete(10, b, TARGET + "/other", SECOND))
        self.assertFalse(d.started(b, 22))

    def test_replacement_after_ready_cannot_take_result(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        self.assertEqual(d.complete(10, a, TARGET, FIRST), ("activate", A))
        self.assertTrue(d.ready(a, 21))
        d.running["A"] = (A, 23)
        self.assertIsNone(d.take(a, 23))
        self.assertIsNone(d.take(a, 21))

    def test_reinstall_expires_choice_even_with_same_name_and_target(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        d.catalog.installed["A"] = Install("sample.a", "A", "2", "Reader A", TARGET)
        self.assertIsNone(d.complete(10, a, TARGET, FIRST))
        self.assertFalse(d.ready(a, 21))
        self.assertIsNone(d.take(a, 21))

    def test_independent_restart_does_not_inherit_choice(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        d.running["A"] = (A, 23)
        self.assertIsNone(d.complete(10, a, TARGET, FIRST))
        self.assertIsNone(d.take(a, 23))

    def test_failed_launch_cannot_be_retried(self):
        d = self.dialog
        b = d.confirm(B, TARGET, True)
        self.assertEqual(d.complete(10, b, TARGET, SECOND), ("start", B))
        d.cancel(b)
        self.assertFalse(d.started(b, 22))
        self.assertIsNone(d.complete(10, b, TARGET, SECOND))
        self.assertNotIn("B", d.running)

    def test_cold_receiver_exits_before_ready(self):
        d = self.dialog
        b = d.confirm(B, TARGET, True)
        self.assertEqual(d.complete(10, b, TARGET, SECOND), ("start", B))
        self.assertTrue(d.started(b, 22))
        del d.running["B"]
        self.assertFalse(d.ready(b, 22))
        self.assertIsNone(d.take(b, 22))
        self.assertIsNone(d.complete(10, b, TARGET, SECOND))

    def test_reinstall_while_dialog_is_visible(self):
        d = self.dialog
        self.assertEqual(d.choices(TARGET), (A, B))
        d.catalog.installed["B"] = Install("sample.b", "B", "2", "Reader B", TARGET)
        self.assertIsNone(d.confirm(B, TARGET, True))

    def test_only_one_cold_start_per_app(self):
        d = self.dialog
        first = d.confirm(B, TARGET, True)
        second = d.confirm(B, TARGET, True)
        self.assertEqual(d.complete(10, first, TARGET, FIRST), ("start", B))
        self.assertIsNone(d.complete(10, second, TARGET, SECOND))
        self.assertTrue(d.started(first, 22))
        self.assertIsNone(d.take(first, 22))
        self.assertFalse(d.ready(first, 21))
        self.assertTrue(d.ready(first, 22))
        self.assertIsNone(d.take(first, 21))
        self.assertEqual(d.take(first, 22), FIRST)

    def test_reinstall_during_launch_allows_fresh_confirmation(self):
        d = self.dialog
        stale = d.confirm(B, TARGET, True)
        self.assertEqual(d.complete(10, stale, TARGET, FIRST), ("start", B))
        fresh = Install("sample.b", "B", "2", "Reader B", TARGET)
        d.catalog.installed["B"] = fresh
        op = d.confirm(fresh, TARGET, True)
        self.assertEqual(d.complete(10, op, TARGET, SECOND), ("start", fresh))
        self.assertFalse(d.started(stale, 22))
        self.assertTrue(d.started(op, 23))
        self.assertTrue(d.ready(op, 23))
        self.assertEqual(d.take(op, 23), SECOND)

    def test_cancel_after_ready_drops_pending_bytes(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        d.complete(10, a, TARGET, FIRST)
        self.assertTrue(d.ready(a, 21))
        d.cancel(a)
        self.assertIsNone(d.take(a, 21))
        self.assertIsNone(d.complete(10, a, TARGET, FIRST))

    def test_removed_after_ready(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        d.complete(10, a, TARGET, FIRST)
        self.assertTrue(d.ready(a, 21))
        del d.catalog.installed["A"]
        self.assertIsNone(d.take(a, 21))

    def test_deadline_is_exclusive_and_does_not_move_on_ready(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        self.tick = 109
        self.assertEqual(d.complete(10, a, TARGET, FIRST), ("activate", A))
        self.assertTrue(d.ready(a, 21))
        b = d.confirm(B, TARGET, True)
        self.tick = 110
        self.assertIsNone(d.take(a, 21))
        self.assertEqual(d.complete(10, b, TARGET, SECOND), ("start", B))
        self.assertTrue(d.started(b, 22))
        self.assertTrue(d.ready(b, 22))
        self.tick = 118
        self.assertEqual(d.take(b, 22), SECOND)

    def test_late_start_does_not_block_another_confirmed_operation(self):
        d = self.dialog
        old = d.confirm(B, TARGET, True)
        self.assertEqual(d.complete(10, old, TARGET, FIRST), ("start", B))
        self.tick = 105
        new = d.confirm(B, TARGET, True)
        self.tick = 110
        self.assertEqual(d.complete(10, new, TARGET, SECOND), ("start", B))
        self.assertFalse(d.started(old, 22))
        self.assertTrue(d.started(new, 23))
        self.tick = 115
        self.assertFalse(d.ready(new, 23))

    def test_expiry_without_a_browser_reply(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        self.tick = 110
        self.assertEqual(d.expire(), 1)
        self.assertEqual(d.expire(), 0)
        self.assertIsNone(d.complete(10, a, TARGET, FIRST))

    def test_save_failure_after_ready_only_revokes_replaced_package(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        b = d.confirm(B, TARGET, True)
        d.complete(10, a, TARGET, FIRST)
        d.complete(10, b, TARGET, SECOND)
        self.assertTrue(d.started(b, 22))
        self.assertTrue(d.ready(a, 21))
        self.assertTrue(d.ready(b, 22))
        d.catalog.block_package(A.package)
        # A failed database save leaves the old entry on disk.
        self.assertEqual(d.catalog.installed[A.app], A)
        self.assertIsNone(d.take(a, 21))
        self.assertEqual(d.choices(TARGET), (B,))
        self.assertIsNone(d.confirm(A, TARGET, True))
        self.assertEqual(d.take(b, 22), SECOND)
        self.assertIsNone(d.take(b, 22))
        self.assertTrue(d.catalog.publish_install(A.package, "2", [(A.app, A.label, TARGET)]))
        fresh = d.catalog.installed[A.app]
        self.assertIsNone(d.confirm(fresh, TARGET, True))  # Old process still running.
        del d.running[A.app]
        self.assertIsNotNone(d.confirm(fresh, TARGET, True))

    def test_publish_is_atomic_and_requires_a_new_generation(self):
        d = self.dialog
        targets = [(B.app, B.label, TARGET)]
        self.assertFalse(d.catalog.publish_install(B.package, "2", targets))
        b = d.confirm(B, TARGET, True)
        self.assertEqual(d.complete(10, b, TARGET, SECOND), ("start", B))
        d.catalog.block_package(B.package)
        self.assertFalse(d.started(b, 22))
        self.assertFalse(d.catalog.publish_install(B.package, B.generation, targets))
        self.assertFalse(d.catalog.publish_install(B.package, "2", targets + [("A", "A", TARGET)]))
        self.assertEqual(d.choices(TARGET), (A,))
        self.assertTrue(d.catalog.publish_install(B.package, "2", targets))
        self.assertIsNone(d.confirm(B, TARGET, True))
        fresh = d.catalog.installed["B"]
        new = d.confirm(fresh, TARGET, True)
        self.assertEqual(d.complete(10, new, TARGET, SECOND), ("start", fresh))

    def test_logout_clears_ready_and_pending_returns(self):
        d = self.dialog
        a = d.confirm(A, TARGET, True)
        b = d.confirm(B, TARGET, True)
        self.assertEqual(d.complete(10, a, TARGET, FIRST), ("activate", A))
        self.assertTrue(d.ready(a, 21))
        d.logout()
        self.assertIsNone(d.take(a, 21))
        self.assertIsNone(d.complete(10, b, TARGET, SECOND))


if __name__ == "__main__":
    unittest.main()
