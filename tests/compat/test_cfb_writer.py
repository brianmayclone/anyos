# SPDX-License-Identifier: MIT
"""Compile the PE32 CFB encoder for the host and read it independently with olefile."""
import ctypes as c
import io
from pathlib import Path
import random
import struct
import subprocess
import tempfile
import unittest

try:
    import olefile
except ImportError:
    olefile = None

ROOT = Path(__file__).resolve().parents[2]


class Item(c.Structure):
    _fields_ = [('name', c.c_uint16 * 32), ('data', c.c_char_p), ('size', c.c_uint32),
                ('parent', c.c_uint32), ('storage', c.c_uint32)]


class CompoundWriter(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        directory = tempfile.TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        lib = Path(directory.name) / 'cfb.so'
        subprocess.run(['cc', '-std=c11', '-O2', '-shared', '-fPIC', '-Wall', '-Wextra',
                        '-Werror', '-I', str(ROOT), '-x', 'c', '-', '-o', str(lib)],
                       input=b'''
#include <stdlib.h>
#include <wctype.h>
#include "libs/libwxecore/win32/cfb_writer.h"
uint16_t wxe_uppercase(uint16_t c) { return (uint16_t)towupper(c); }
uint32_t encode(const CfbItem *p, uint32_t n, uint8_t **out, uint32_t *len) {
    return cfb_encode(p, n, out, len);
}
void release(void *out) { free(out); }
''', check=True)
        cls.dll = c.CDLL(str(lib))
        cls.dll.encode.restype = c.c_uint32
        cls.dll.encode.argtypes = [c.POINTER(Item), c.c_uint32, c.POINTER(c.c_void_p),
                                    c.POINTER(c.c_uint32)]
        cls.dll.release.argtypes = [c.c_void_p]
        cls.dll.release.restype = None

    def encode(self, entries, expected=0):
        items = (Item * len(entries))()
        for item, (name, data, *location) in zip(items, entries):
            if location:
                item.parent, item.storage = location
            raw = name.encode('utf-16-le')
            self.assertLessEqual(len(raw), c.sizeof(item.name))
            c.memmove(item.name, raw, len(raw))
            item.size = len(data)
            item.data = data or None
        address = c.c_void_p(1)
        size = c.c_uint32(1)
        hr = self.dll.encode(items, len(items), c.byref(address), c.byref(size))
        self.assertEqual(hex(hr), hex(expected))
        if expected:
            self.assertFalse(address.value)
            self.assertEqual(size.value, 0)
            return
        try:
            return c.string_at(address, size.value)
        finally:
            self.dll.release(address)

    def test_errors(self):
        for name in ('', 'x' * 32, 'a/b', 'a:b', 'a!b', 'a\\b'):
            self.encode([(name, b'')], 0x800300fc)
        self.encode([('a', b''), ('A', b'')], 0x80030050)
        self.encode([(str(i), b'') for i in range(8193)], 0x80030070)
        self.encode([('a', bytes(1 << 22)), ('b', b'1')], 0x80030070)

    def test_invalid_tree(self):
        folder = ('folder', b'', 0, 1)
        for entries in [
                [('x', b'', 1, 1)],
                [('x', b'', 2, 0), folder],
                [('x', b''), ('y', b'', 1, 0)],
                [('x', b'', 255, 0)],
                [('x', b'', 0, 2)],
                [('x', b'data', 0, 1)]]:
            self.encode(entries, 0x80030057)
        self.encode([folder, ('X', b'', 1, 1), ('x', b'', 1, 0)], 0x80030050)

    @unittest.skipUnless(olefile, 'install python3-olefile for independent CFB readback')
    def test_nested_storages(self):
        large = bytes(range(256)) * 17
        image = self.encode([
            ('Left', b'', 0, 1), ('Right', b'', 0, 1), ('Child', b'', 1, 1),
            ('Data', b'right', 2, 0), ('Data', b'root'), ('Data', large, 3, 0),
            ('Empty', b'', 2, 1), ('Data', b'left', 1, 0), ('Child', b'', 2, 0)])
        expected = {'Data': b'root', 'Left/Data': b'left', 'Right/Data': b'right',
                    'Left/Child/Data': large, 'Right/Child': b''}
        with olefile.OleFileIO(io.BytesIO(image), raise_defects=olefile.DEFECT_UNSURE) as doc:
            self.assertEqual({'/'.join(p) for p in doc.listdir()}, set(expected))
            self.assertEqual({'/'.join(p) for p in doc.listdir(streams=False, storages=True)},
                             {'Left', 'Right', 'Left/Child', 'Right/Empty'})
            for path, data in expected.items():
                self.assertEqual(doc.openstream(path).read(), data)

    def test_all_tree_sizes(self):
        rng = random.Random(123)
        for count in [*range(65), 127, 128, 1000, 8192]:
            entries = [('z' * (i % 5) + str(i), b'a') for i in range(count)]
            rng.shuffle(entries)
            image = self.encode(entries)
            root = 512 + 512 * struct.unpack_from('<I', image, 48)[0]
            seen = set()
            inorder = []

            def visit(index, parent_red):
                if index == 0xffffffff:
                    return 0
                self.assertIn(index, range(1, count + 1))
                self.assertNotIn(index, seen)
                seen.add(index)
                pos = root + 128 * index
                color, left, right = struct.unpack_from('<BII', image, pos + 67)
                self.assertIn(color, (0, 1))
                self.assertFalse(parent_red and not color)
                height = visit(left, not color)
                size = struct.unpack_from('<H', image, pos + 64)[0]
                inorder.append(image[pos:pos + size - 2].decode('utf-16-le'))
                self.assertEqual(height, visit(right, not color))
                return height + color

            visit(struct.unpack_from('<I', image, root + 76)[0], True)
            self.assertEqual(inorder, sorted((k for k, _ in entries), key=lambda k: (len(k), k.upper())))

    @unittest.skipUnless(olefile, 'install python3-olefile for independent CFB readback')
    def test_readback(self):
        rng = random.Random(42)
        lengths = [0, 1, 63, 64, 65, 511, 512, 513, 4095, 4096, 4097, 65536]
        cases = [[], [('empty', b'')], [('a' * 31, rng.randbytes(1 << 22))],
                 [(str(i), rng.randbytes(4095)) for i in range(64)],
                 [('Daten' + str(i), rng.randbytes(n)) for i, n in enumerate(lengths)]]
        for entries in cases:
            with olefile.OleFileIO(io.BytesIO(self.encode(entries)),
                                   raise_defects=olefile.DEFECT_UNSURE) as doc:
                self.assertEqual(sorted(doc.listdir()), sorted([k] for k, _ in entries))
                for name, data in entries:
                    self.assertEqual(doc.openstream(name).read(), data)


if __name__ == '__main__':
    unittest.main()
