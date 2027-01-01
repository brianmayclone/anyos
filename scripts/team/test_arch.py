import unittest
from arch import check


class Tests(unittest.TestCase):
    def one(self, path, before, after, *added):
        return len(check(lambda p: before, lambda p: after, [path], lambda p: added))

    def test_size(self):
        self.assertEqual([self.one("kernel/src/a.rs", *n) for n in ((0, 800), (0, 801), (1400, 1501), (2000, 2020), (2000, 2021), (2000, 1000))], [0, 1, 1, 0, 1, 0])
        self.assertEqual(self.one("kernel/src/kunit/a.rs", 0, 5000), 0)

    def test_borders(self):
        self.assertEqual(self.one("apps/a/src/main.rs", 9, 9, '#[path = "../../b/src/x.rs"]'), 1)
        self.assertEqual(self.one("kernel/src/drivers/mod.rs", 9, 9, '#[path = "../../../drivers/x.rs"]'), 0)
        self.assertEqual(self.one("libs/libwxecore/win32/d3d.c", 9, 9, "open i915"), 1)
        self.assertEqual(self.one("drivers/gpu/x.rs", 9, 9, "open i915"), 0)


unittest.main()
