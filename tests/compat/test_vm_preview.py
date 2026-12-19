"""Check which compatibility test desktops may be published on the LAN."""
import os
from pathlib import Path
import unittest
from unittest.mock import patch

import vm_preview


class PreviewTests(unittest.TestCase):
    def details(self, path, **env):
        with patch.dict(os.environ, env, clear=True):
            return vm_preview.preview_details(path)

    def test_build_default(self):
        root = Path(vm_preview.__file__).resolve().parents[2]
        self.assertEqual(self.details(root / "build/Office/Setup/verify.log"),
                         {"group": "Office", "name": "Setup"})

    def test_external_log_needs_explicit_label(self):
        path = "/dev/shm/private/verify.log"
        self.assertIsNone(self.details(path))
        self.assertEqual(self.details(path, ANYOS_VM_PREVIEW_LABEL="Surf/YouTube Watch"),
                         {"group": "Surf", "name": "YouTube Watch"})

    def test_disabled_wins(self):
        self.assertIsNone(self.details("log", ANYOS_VM_PREVIEW="0", ANYOS_VM_PREVIEW_LABEL="AXE/Aegis"))

    def test_invalid_labels_fail_closed(self):
        for label in ("", "A", "A/", "A/../secret", "A/name\n", "A/" + "a" * 49):
            with self.subTest(label=label):
                self.assertIsNone(self.details("log", ANYOS_VM_PREVIEW_LABEL=label))


if __name__ == "__main__":
    unittest.main()
