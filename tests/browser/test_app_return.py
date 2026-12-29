"""Host tests of the acceptance checker, without a session service or browser."""
from dataclasses import replace
import unittest

from app_return_cases import CASES, Observation, check_case


def trace(name):
    return [step.expected for step in CASES[name]] + [Observation()]


class ReturnChecks(unittest.TestCase):
    def test_reverse_completion_after_swapped_tabs(self):
        check_case("parallel", [
            Observation(choice="A", timeline=("bound A1",)), Observation(choice="B"),
            Observation("refused"), Observation("refused"),
            Observation("submitted", outcome="acknowledged", launches=("start B",), ready=("B",),
                        receipts_b=("match 2",), timeline=("started B1", "ready B1", "received B1")),
            Observation("submitted", outcome="acknowledged", launches=("activate A",), ready=("A",),
                            receipts_a=("match 1",), timeline=("ready A1", "received A1")),
            Observation("refused"), Observation("refused"), Observation(),
        ])

    def test_foreign_tab_cannot_consume_the_live_operation(self):
        rows = [Observation(choice="A", timeline=("bound A1",)), Observation(), Observation(), Observation("refused"),
                Observation("submitted", outcome="acknowledged", launches=("activate A",), ready=("A",),
                            receipts_a=("match 1",), timeline=("ready A1", "received A1")),
                Observation()]
        check_case("unrelated", rows)
        rows[4] = Observation("refused")
        with self.assertRaises(AssertionError):
            check_case("unrelated", rows)

    def test_same_id_and_path_do_not_restore_selection(self):
        rows = [Observation(choice="A", timeline=("bound A1",)), Observation(), Observation(),
                Observation("submitted", outcome="refused"), Observation()]
        check_case("reinstall", rows)
        rows[3] = Observation("submitted", outcome="acknowledged", launches=("start A",), ready=("A",),
                            receipts_a=("match 1",), timeline=("ready A1", "received A1"))
        with self.assertRaises(AssertionError):
            check_case("reinstall", rows)

    def test_wrong_recipient_or_value(self):
        for change in (dict(receipts_a=("match 2",)), dict(receipts_b=("mismatch",)),
                       dict(receipts_b=("match 1",)), dict(receipts_b=("match 2", "match 2"))):
            with self.subTest(change=change):
                rows = trace("parallel")
                rows[4] = replace(rows[4], **change)
                with self.assertRaises(AssertionError):
                    check_case("parallel", rows)

    def test_activation_alone_is_not_receipt(self):
        rows = trace("parallel")
        rows[5] = replace(rows[5], receipts_a=())
        with self.assertRaisesRegex(AssertionError, "receipts_a"):
            check_case("parallel", rows)

    def test_refusal_produces_no_side_effect_even_after_reinstall(self):
        for name, steps in CASES.items():
            for i, step in enumerate(steps):
                if "refused" not in (step.expected.navigation, step.expected.outcome):
                    continue
                for change in (dict(launches=("start B",)), dict(receipts_a=("match 1",)),
                               dict(receipts_b=("match 2",)), dict(outcome="acknowledged")):
                    with self.subTest(case=name, action=step.action, change=change):
                        rows = trace(name)
                        rows[i] = replace(rows[i], **change)
                        with self.assertRaises(AssertionError):
                            check_case(name, rows)

    def test_lost_acknowledgement_cannot_imply_success_or_retry(self):
        name = "lost acknowledgement"
        rows = [Observation(choice="A", timeline=("bound A1",)), Observation(),
                Observation("submitted", outcome="unknown", launches=("activate A",), ready=("A",),
                            receipts_a=("match 1",), timeline=("ready A1", "received A1")),
                Observation("refused"), Observation()]
        check_case(name, rows)
        for i, change in [(2, dict(outcome="acknowledged")), (2, dict(outcome="refused")),
                          (3, dict(launches=("activate A",))), (4, dict(receipts_a=("match 1",)))]:
            bad = rows.copy()
            bad[i] = replace(rows[i], **change)
            with self.assertRaises(AssertionError):
                check_case(name, bad)

    def test_cold_start_without_ready_cannot_report_receipt_or_retry(self):
        rows = [Observation(choice="B"), Observation(),
                Observation("submitted", outcome="failed", launches=("start B",),
                            timeline=("started B1", "exited B1")),
                Observation("refused"), Observation()]
        check_case("exit before ready", rows)
        for i, change in [(2, dict(ready=("B",))), (2, dict(launches=("failed B",))), (2, dict(outcome="acknowledged")),
                          (2, dict(receipts_b=("match 2",))), (3, dict(launches=("start B",)))]:
            bad = rows.copy()
            bad[i] = replace(rows[i], **change)
            with self.assertRaises(AssertionError):
                check_case("exit before ready", bad)

    def test_new_process_cannot_inherit_the_previous_choice(self):
        rows = [Observation(choice="A", timeline=("bound A1",)), Observation(timeline=("exited A1",)),
                Observation(launches=("start A",), timeline=("started A2",)),
                Observation("submitted", outcome="refused"), Observation("refused"), Observation()]
        check_case("replacement instance", rows)
        rows[3] = Observation("submitted", outcome="acknowledged", launches=("activate A",),
                              receipts_a=("match 1",))
        with self.assertRaises(AssertionError):
            check_case("replacement instance", rows)

    def test_counts_alone_cannot_establish_order_or_instance(self):
        for case, step, timeline in [
            ("parallel", 4, ("started B1", "received B1", "ready B1")),
            ("parallel", 5, ("ready A1", "received A2")),
            ("exit before ready", 2, ("started B1",)),
            ("exit before ready", 2, ("started B1", "exited B2")),
            ("replacement instance", 1, ()),
            ("replacement instance", 2, ("started A1",)),
        ]:
            with self.subTest(case=case, step=step, timeline=timeline):
                rows = trace(case)
                rows[step] = replace(rows[step], timeline=timeline)
                with self.assertRaisesRegex(AssertionError, "timeline"):
                    check_case(case, rows)

    def test_incomplete_extra_or_late_receipt(self):
        rows = trace("launch failure")
        for bad in (rows[:-1], rows[:-1] + [None], rows + [Observation()], rows[:-1] + [Observation(receipts_a=("late",))]):
            with self.assertRaises(AssertionError):
                check_case("launch failure", bad)

    def test_choice_and_launch_checked_separately_without_echoing_input(self):
        for i, change in [(0, dict(choice="unexpected")), (4, dict(launches=("unexpected",)))]:
            rows = trace("parallel")
            rows[i] = replace(rows[i], **change)
            with self.assertRaises(AssertionError) as error:
                check_case("parallel", rows)
            self.assertNotIn("unexpected", str(error.exception))


if __name__ == "__main__":
    unittest.main()
