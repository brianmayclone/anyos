# SPDX-License-Identifier: MIT
"""Offline installer transitions against the shared dialog catalog."""
from copy import deepcopy
from dataclasses import replace
import unittest

from package_generation import Installer, Package, State
from return_dialog import Dialog, Installations, Session


TARGET = 'sample://app/return'
APP = Package('reader', '1.0', '/Applications/Reader.app',
              (('A', 'Reader', TARGET),))


class Generations(unittest.TestCase):
    def setUp(self):
        self.state = State()
        self.catalog = Installations()
        self.installer = Installer(self.catalog, self.state)
        self.assertEqual(self.install(APP), 'installed')
        self.original, = self.catalog.choices(TARGET)

    def install(self, package, **kwargs):
        def replace_files():
            self.assertEqual(self.catalog.choices(TARGET), ())
            self.assertIn(APP.name, self.state.blocked)
            return package
        return self.installer.change(APP.name, replace_files, lambda _: True,
                                     lambda: package, **kwargs)

    def test_noop_and_early_cancel_leave_the_original(self):
        self.assertEqual(self.installer.change(APP.name, None, self.fail, self.fail), 'unchanged')
        self.assertEqual(self.install(APP, prepare=False), 'aborted')
        self.assertEqual(self.catalog.choices(TARGET), (self.original,))

    def test_replacement_and_upgrade_rotate_generation(self):
        for version in ('1.0', '2.0'):
            old, = self.catalog.choices(TARGET)
            self.assertEqual(self.install(replace(APP, version=version)), 'installed')
            fresh, = self.catalog.choices(TARGET)
            self.assertNotEqual(old.generation, fresh.generation)
            self.assertEqual(replace(old, generation=fresh.generation), fresh)

    def test_picker_survives_noop_but_not_identical_file_replacement(self):
        d = Dialog(Session(1000, 1), 10, catalog=self.catalog, lifetime=10, clock=lambda: 0)
        first = d.picker(TARGET)
        second = d.picker(TARGET)
        self.installer.change(APP.name, None, self.fail, self.fail)
        self.assertIsNotNone(first.decide(0, True))
        self.assertEqual(self.install(APP), 'installed')
        self.assertFalse(d.bindings())
        self.assertIsNone(second.decide(0, True))
        self.assertIsNotNone(d.picker(TARGET).decide(0, True))

    def test_remove_and_reinstall_at_same_path(self):
        self.assertEqual(self.install(None), 'removed')
        self.assertFalse(Installer(Installations(), deepcopy(self.state)).restore(APP.name, APP))
        self.assertEqual(self.install(APP), 'installed')
        self.assertNotEqual(self.catalog.choices(TARGET), (self.original,))

    def test_save_failure_keeps_old_record_blocked_after_reload(self):
        for changed in (APP, None):
            result = self.installer.change(APP.name, lambda: changed, lambda _: False, self.fail)
            self.assertEqual(result, 'blocked')
            self.assertEqual(self.catalog.choices(TARGET), ())
            self.assertIn(APP.name, self.state.committed)
            new = Installer(Installations(), deepcopy(self.state))
            self.assertFalse(new.restore(APP.name, APP))
            self.assertEqual(new.catalog.choices(TARGET), ())

    def test_abort_during_replacement_and_failed_target_check(self):
        def interrupt():
            raise InterruptedError
        with self.assertRaises(InterruptedError):
            self.installer.change(APP.name, interrupt, self.fail, self.fail)
        self.assertFalse(Installer(Installations(), deepcopy(self.state)).restore(APP.name, APP))
        result = self.installer.change(APP.name, lambda: APP, lambda _: True, lambda: None)
        self.assertEqual(result, 'blocked')
        self.assertEqual(self.catalog.choices(TARGET), ())

    def test_restore_requires_known_generation_and_same_verified_target(self):
        self.assertFalse(Installer(Installations(), State()).restore(APP.name, APP))
        for changed in (replace(APP, path='/elsewhere'), replace(APP, targets=())):
            self.assertFalse(Installer(Installations(), deepcopy(self.state)).restore(APP.name, changed))
        other = Installer(Installations(), deepcopy(self.state))
        self.assertTrue(other.restore(APP.name, APP))
        self.assertEqual(other.catalog.choices(TARGET), (self.original,))

    def test_unknown_or_inconsistent_saved_generation_stays_blocked(self):
        for value in (None, '', '0', '01', '-1', 'legacy', '2'):
            state = State(serial=1, committed={APP.name: (value, APP)})
            other = Installer(Installations(), state)
            self.assertFalse(other.restore(APP.name, APP))
            self.assertEqual(other.catalog.choices(TARGET), ())

    def test_publication_failure_does_not_restore_an_old_choice(self):
        invalid = replace(APP, targets=(('A', '', TARGET),))
        self.assertEqual(self.install(invalid), 'blocked')
        other = Installer(Installations(), deepcopy(self.state))
        for package in (APP, invalid):
            self.assertFalse(other.restore(APP.name, package))
        self.assertEqual(self.catalog.choices(TARGET), ())
        self.assertEqual(self.install(APP), 'installed')
        self.assertNotEqual(self.catalog.choices(TARGET), (self.original,))

    def test_second_login_reuses_catalog_without_republishing(self):
        def login(number):
            return Dialog(Session(1000, number), 10, catalog=self.catalog,
                          lifetime=10, clock=lambda: 0)
        first = login(1)
        old = first.picker(TARGET)
        first.logout()
        second = login(2)
        with self.assertRaises(ValueError):
            self.installer.restore(APP.name, APP)
        self.assertEqual(second.choices(TARGET), (self.original,))
        self.assertIsNone(old.decide(0, True))
        self.assertIsNotNone(second.picker(TARGET).decide(0, True))

    def test_replacement_after_snapshot_restore_uses_next_generation(self):
        self.catalog = Installations()
        self.state = deepcopy(self.state)
        self.installer = Installer(self.catalog, self.state)
        self.assertTrue(self.installer.restore(APP.name, APP))
        self.assertEqual(self.catalog.choices(TARGET), (self.original,))
        self.assertEqual(self.install(APP), 'installed')
        fresh, = self.catalog.choices(TARGET)
        self.assertNotEqual(fresh.generation, self.original.generation)
        self.assertEqual(replace(fresh, generation=self.original.generation), self.original)

    def test_removed_app_id_can_move_to_another_package_before_and_after_reload(self):
        second = replace(APP, name='replacement')
        dialog = Dialog(Session(1000, 1), 10, catalog=self.catalog, lifetime=10, clock=lambda: 0)
        pending = dialog.picker(TARGET)
        self.assertEqual(self.install(None), 'removed')
        loaded = Installer(Installations(), deepcopy(self.state))
        for installer in (self.installer, loaded):
            with self.subTest(reloaded=installer is loaded):
                self.assertEqual(installer.change(second.name, lambda: second,
                                                  lambda _: True, lambda: second), 'installed')
                fresh, = installer.catalog.choices(TARGET)
                self.assertEqual(fresh.package, second.name)
                self.assertNotEqual(fresh.generation, self.original.generation)
        self.assertIsNone(pending.decide(0, True))
        self.assertEqual(loaded.catalog.choices(TARGET), self.catalog.choices(TARGET))

    def test_failed_removal_keeps_app_id_reserved_across_reload(self):
        second = replace(APP, name='replacement')
        result = self.installer.change(APP.name, lambda: None, lambda _: False, self.fail)
        self.assertEqual(result, 'blocked')
        loaded = Installer(Installations(), deepcopy(self.state))
        self.assertFalse(loaded.restore(APP.name, APP))
        for installer in (self.installer, loaded):
            with self.subTest(reloaded=installer is loaded):
                self.assertEqual(installer.change(second.name, lambda: second,
                                                  lambda _: True, lambda: second), 'blocked')
                self.assertNotIn(second.name, installer.state.committed)
                self.assertEqual(installer.catalog.choices(TARGET), ())

    def test_removal_requires_blocking_and_preserves_unrelated_apps(self):
        self.assertFalse(self.catalog.remove_package(APP.name))
        other = Package('other', '1', '/Other', (('B', 'Other', TARGET),))
        self.assertEqual(self.installer.change(other.name, lambda: other,
                                              lambda _: True, lambda: other), 'installed')
        self.assertEqual(self.installer.change(APP.name, lambda: None,
                                              lambda _: True, self.fail), 'removed')
        self.assertEqual(set(self.catalog.installed), {'B'})
        self.assertFalse(self.catalog.publish_install(APP.name, self.original.generation, APP.targets))
        self.assertEqual([app.app for app in self.catalog.choices(TARGET)], ['B'])

    def test_rejected_id_change_reserves_only_the_last_confirmed_ids(self):
        for targets in ((('B', '', TARGET),),
                        (('B', 'First', TARGET), ('B', 'Duplicate', TARGET)),
                        (('B', 'First', TARGET), ('C', 'Last', ''))):
            with self.subTest(targets=targets):
                saved = deepcopy(self.state)
                warm = Installer(Installations(), saved)
                self.assertTrue(warm.restore(APP.name, APP))
                bad = replace(APP, targets=targets)
                self.assertEqual(warm.change(APP.name, lambda: bad, lambda _: True,
                                             lambda: bad), 'blocked')
                cold = Installer(Installations(), deepcopy(saved))
                self.assertFalse(cold.restore(APP.name, APP))
                for installer in (warm, cold):
                    with self.subTest(reloaded=installer is cold):
                        other = replace(APP, name='other')
                        self.assertEqual(installer.change(other.name, lambda: other,
                                                          lambda _: True, lambda: other), 'blocked')
                        self.assertEqual(installer.state.committed, self.state.committed)
                        self.assertEqual(installer.catalog.choices(TARGET), ())
                        valid = replace(other, targets=(('B', 'Other', TARGET),))
                        self.assertEqual(installer.change(other.name, lambda: valid,
                                                          lambda _: True, lambda: valid), 'installed')
                        result, = installer.catalog.choices(TARGET)
                        self.assertEqual((result.app, result.package), ("B", other.name))
