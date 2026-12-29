"""Exercise Orbit's Dock checks with synthetic desktop frames."""
import os
import unittest
from unittest.mock import Mock, call, patch

from PIL import Image

with patch.dict(os.environ):
    import axe_guest


def frame(x, *, score=True):
    image = Image.new("RGB", (1024, 768))
    if score:
        image.paste(axe_guest.MARK, (323, 80, 356, 90))
    if x is not None:
        image.paste(axe_guest.PLANET, (x, 200, x + 24, 224))
    return image


class OrbitRestoreTest(unittest.TestCase):
    def replay(self, hidden, restored, later):
        mouse = Mock()
        with patch.object(axe_guest, "picture", side_effect=[hidden, restored, later]), \
                patch.object(axe_guest.time, "sleep"):
            axe_guest.check_restore(None, mouse, 660, frame(400))
        self.assertEqual(mouse.call_args_list, [
            call((336, 51), "left-down", "left-up"),
            call((660, 726), "left-down", "left-up"),
        ])

    def test_restores_from_configured_icon(self):
        self.replay(frame(None, score=False), frame(500), frame(550))

    def test_planet_still_visible_while_minimized(self):
        with self.assertRaisesRegex(RuntimeError, "still visible"):
            self.replay(frame(400, score=False), frame(500), frame(550))

    def test_score_disappears_after_restore(self):
        with self.assertRaisesRegex(RuntimeError, "score lost"):
            self.replay(frame(None, score=False), frame(500), frame(550, score=False))

    def test_planet_frozen_after_restore(self):
        with self.assertRaisesRegex(RuntimeError, "planet stopped"):
            self.replay(frame(None, score=False), frame(500), frame(500))


if __name__ == "__main__":
    unittest.main()
