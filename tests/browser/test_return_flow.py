# SPDX-License-Identifier: MIT
"""Drive the serial dialog model from the browser contract's synthetic actions.

The tabs, launcher and receivers here are fixtures. Only check_case reads
expected observations. Nothing launches, navigates or crosses a process boundary.
"""
from collections import Counter
from dataclasses import dataclass, replace
from itertools import count
import unittest
from unittest.mock import patch

from app_return_cases import CASES, Observation, check_case
from return_dialog import Dialog, Installations, RecipientRow, Session
from test_return_dialog import A, B, TARGET, FIRST, SECOND


@dataclass
class Tab:
    operation: int | None = None
    generation: int = 0


class Flow:
    def __init__(self):
        self.tick = 0
        self.dialog = Dialog(Session(1000, 1), 10, catalog=Installations(),
                             lifetime=10, clock=lambda: self.tick)
        self.dialog.catalog.installed.update(A=A, B=B)
        self.dialog.running[A.app] = (A, 21)
        self.instances = count(22)
        self.labels = {21: "A1"}
        self.serial = Counter(A=1)
        self.tabs = {}
        self.redirects = {}
        self.fail_start = self.stop_before_ready = self.drop_reply = None

    def start(self, install):
        instance = next(self.instances)
        self.serial[install.app] += 1
        self.labels[instance] = f"{install.app}{self.serial[install.app]}"
        return instance

    def submit(self, number, tab):
        owner, generation, op = self.redirects[number]
        if tab is not owner or tab.generation != generation or tab.operation != op:
            return Observation(navigation="refused")
        tab.operation = None
        command = self.dialog.complete(10, op, TARGET, {"1": FIRST, "2": SECOND}[number])
        if command is None:
            return Observation("submitted", outcome="refused")
        action, item = command
        app = item.app
        events = []
        result = Observation("submitted", outcome="failed", launches=(f"{action} {app}",))
        if action == "start":
            if self.fail_start == app:
                self.fail_start = None
                self.dialog.cancel(op)
                return replace(result, launches=(f"failed {app}",))
            instance = self.start(item)
            events.append("started " + self.labels[instance])
            if not self.dialog.started(op, instance):
                return replace(result, timeline=tuple(events))
            if self.stop_before_ready == app:
                self.stop_before_ready = None
                del self.dialog.running[app]
                events.append("exited " + self.labels[instance])
                self.dialog.cancel(op)
                return replace(result, timeline=tuple(events))
        else:
            _, instance = self.dialog.running[app]
        if (self.dialog.running.get(app) != (item, instance)
                or self.dialog.bindings().get(op) != (item, instance)):
            return None
        if not self.dialog.ready(op, instance):
            return replace(result, timeline=tuple(events))
        events.append("ready " + self.labels[instance])
        result = replace(result, ready=(app,))
        data = self.dialog.take(op, instance)
        if data is None:
            return replace(result, timeline=tuple(events))
        events.append("received " + self.labels[instance])
        receipt = {FIRST: "match 1", SECOND: "match 2"}.get(data, "mismatch")
        status = "acknowledged"
        if self.drop_reply == app:
            self.drop_reply = None
            status = "unknown"
        return replace(result, outcome=status, timeline=tuple(events),
                       **{"receipts_" + app.lower(): (receipt,)})

    def step(self, action):
        d = self.dialog
        match action.split():
            case ["choose", app, name]:
                picker = d.picker(TARGET)
                rows = picker.rows
                index = next((i for i, row in enumerate(rows) if row.app == app), None)
                op = picker.decide(index, True)
                if op is None:
                    return None
                self.tabs[name] = tab = Tab(op)
                # Fixture labels are independent of system operation IDs.
                self.redirects[name[1:]] = (tab, tab.generation, op)
                binding = d.bindings().get(op)
                if (binding is None or binding[0] != self.dialog.catalog.installed.get(app)
                        or RecipientRow.from_install(binding[0]) != rows[index]):
                    return None
                instance = binding[1]
                timeline = ("bound " + self.labels[instance],) if instance else ()
                return Observation(choice=binding[0].app, timeline=timeline)
            case ["open", *name]:
                self.tabs[" ".join(name)] = Tab()
            case ["close", *name]:
                d.cancel(self.tabs.pop(" ".join(name)).operation)
            case ["hold", "redirect", number, name]:
                tab = self.tabs[name]
                self.redirects[number] = (tab, tab.generation, tab.operation)
            case ["reload", name] | ["replace", "navigation", name]:
                self.tabs[name].generation += 1
                d.cancel(self.tabs[name].operation)
            case ["return", number, name]:
                return self.submit(number, self.tabs[name])
            case ["cancel", number]:
                tab, _, op = self.redirects[number]
                tab.operation = None
                d.cancel(op)
            case ["expire", number]:
                self.tick += 10
                d.expire()
                self.redirects[number][0].operation = None
            case ["end", "session"]:
                d.logout()
                for tab in self.tabs.values():
                    tab.operation = None
            case ["uninstall", app]:
                d.catalog.block_package(d.catalog.installed[app].package)
            case ["install", app, "same", "ID", "and", "path"]:
                item = d.catalog.installed[app]
                if not d.catalog.publish_install(item.package, "2", [(app, item.label, item.target)]):
                    return None
            case ["stop", app]:
                _, instance = d.running.pop(app)
                return Observation(timeline=("exited " + self.labels[instance],))
            case ["restart", app, "same", "installation"]:
                item = d.catalog.installed[app]
                instance = self.start(item)
                d.running[app] = (item, instance)
                return Observation(launches=("start " + app,), timeline=("started " + self.labels[instance],))
            case ["drop", "reply", "after", app, "receives"]:
                self.drop_reply = app
            case ["stop", app, "after", "start", "before", "ready"]:
                self.stop_before_ready = app
            case ["fail", "next", "start", app]:
                self.fail_start = app
            case ["drain"]:
                if d.bindings():
                    return None
            case _:
                raise ValueError("unrecognized synthetic action")
        return Observation()


class ReturnFlowTests(unittest.TestCase):
    def test_contract(self):
        for name, steps in CASES.items():
            with self.subTest(case=name):
                flow = Flow()
                rows = [flow.step(step.action) for step in steps]
                check_case(name, rows + [flow.step("drain")])

    def test_missing_cancellation_leaves_an_observable_operation(self):
        flow = Flow()
        flow.step("choose A T1")
        with patch.object(flow.dialog, "cancel", return_value=None):
            flow.step("cancel 1")
        self.assertIsNone(flow.step("drain"))

    def test_receiver_observes_changed_bytes(self):
        flow = Flow()
        flow.step("choose A T1")
        with patch.object(flow.dialog, "take", return_value=FIRST.replace(b"%2B", b"+")):
            self.assertEqual(flow.step("return 1 T1").receipts_a, ("mismatch",))

    def test_cold_receiver_cannot_take_after_revocation(self):
        flow = Flow()
        flow.step("choose B T2")
        ready = flow.dialog.ready

        def revoke(op, instance):
            self.assertEqual(flow.dialog.running["B"], (B, instance))
            self.assertTrue(ready(op, instance))
            flow.dialog.catalog.block_package(B.package)
            return True

        with patch.object(flow.dialog, "ready", revoke):
            row = flow.step("return 2 T2")
        self.assertEqual(row.timeline, ("started B1", "ready B1"))
        self.assertEqual(row.outcome, "failed")
        self.assertFalse(row.receipts_b)


if __name__ == "__main__":
    unittest.main()
