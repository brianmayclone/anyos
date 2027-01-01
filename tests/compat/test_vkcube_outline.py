# SPDX-License-Identifier: MIT
"""Offline controls for vkcube_outline."""
import unittest

from PIL import Image, ImageDraw

from vkcube_outline import outline


def cube(grey=51):
    image = Image.new("RGB", (200, 200), (grey,) * 3)
    ImageDraw.Draw(image).polygon([(47, 51), (114, 39), (160, 69), (159, 147),
                                   (80, 157), (38, 135)], fill="green")
    return image


class CubeOutline(unittest.TestCase):
    def test_rounding_and_both_clear_colours(self):
        for grey in (51, 124):
            self.assertEqual(outline(cube(grey)), [])

    def test_two_frames_joined_halfway(self):
        image = cube()
        image.paste(cube().crop((0, 100, 180, 200)), (20, 100))
        screen = Image.new("RGB", (400, 400))
        screen.paste(image, (50, 80))
        dents = outline(screen, (50, 80, 250, 280))
        self.assertEqual([(d["y"], d["side"]) for d in dents], [(179, "right"), (180, "left")])

    def test_blank_disconnected_and_clipped_are_inconclusive(self):
        broken = cube()
        ImageDraw.Draw(broken).rectangle((0, 80, 199, 100), fill=(51,) * 3)
        for image, box in [(Image.new("RGB", (200, 200), (51,) * 3), None),
                           (broken, None), (cube(), (0, 0, 145, 200)), (cube(), (-1, 0, 200, 200))]:
            with self.subTest(box=box), self.assertRaises(ValueError):
                outline(image, box)

    def test_inside_a_face_is_outside_the_measurement(self):
        image = cube()
        ImageDraw.Draw(image).rectangle((60, 90, 130, 120), fill="red")
        self.assertEqual(outline(image), [])


if __name__ == "__main__":
    unittest.main()
