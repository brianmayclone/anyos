"""Check the WebView button search with synthetic viewer pictures."""
import unittest

from PIL import Image

from web_view import clicked_button


class ClickedButtonTest(unittest.TestCase):
    def test_second_button_on_same_row(self):
        screen = Image.new("RGB", (420, 60))
        screen.paste("lime", (0, 0, 200, 60))
        self.assertFalse(clicked_button(screen))
        screen.paste("lime", (220, 0, 420, 60))
        screen.paste("white", (290, 22, 350, 38))
        self.assertTrue(clicked_button(screen))

    def test_unaligned_byte_match_before_button(self):
        # Starting two bytes into red pixels gives the same bytes as green.
        screen = Image.new("RGB", (420, 60))
        screen.paste("red", (0, 0, 201, 60))
        screen.paste("white", (70, 22, 130, 38))
        self.assertFalse(clicked_button(screen))
        screen.paste("lime", (220, 0, 420, 60))
        screen.paste("white", (290, 22, 350, 38))
        self.assertTrue(clicked_button(screen))

    def test_overlapping_edges(self):
        screen = Image.new("RGB", (201, 60), "lime")
        screen.paste("white", (200, 5, 201, 55))
        self.assertTrue(clicked_button(screen))


if __name__ == "__main__":
    unittest.main()
