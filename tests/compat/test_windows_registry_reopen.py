# SPDX-License-Identifier: MIT
"""Check that each registry test ran the intended command and process pair."""
import unittest

from windows_registry_reopen import cases, verify


class ReplacementTest(unittest.TestCase):
    def test_all_modes(self):
        matrix = list(cases())
        self.assertEqual(len(set(matrix)), 14)
        for parent, argument, child in matrix:
            with self.subTest(parent=parent, argument=argument):
                def spawn(name, tid):
                    kind = "pe32+" if name.endswith("64.exe") else "pe32"
                    return f"wxe spawn: '/dir/{name}' -> T{tid} ({kind}, 20 pages)\n"

                lines = spawn(parent, 11)
                if child:
                    lines += spawn(child, 12) + "lxe exit: tid=12 parent=11 code=0 waiter=11\n"
                    mode = "b" if argument.startswith("@=") else "v" if argument.startswith("@@") else "c"
                    marker = "registry cursor " + mode
                else:
                    marker = "registry reopen bits 0000" + parent[5:7]
                lines += marker + "\r\nwxe run: process 11 exited with 0\n"

                def parse(text):
                    return verify(text.encode(), parent, argument, child)

                self.assertEqual(parse(lines), 0)
                self.assertEqual(parse(lines.replace("exited with 0", "exited with 189")), 189)
                for bad in (lines.replace(marker, ""), lines.replace(marker, marker + "\n" + marker),
                            lines.replace("process 11", "process 12"), lines.replace("pe32", "unknown")):
                    with self.assertRaises(RuntimeError):
                        parse(bad)
                if child:
                    other = "v" if mode == "c" else "c"
                    for bad in (lines.replace("cursor " + mode, "cursor " + other),
                                lines.replace("code=0", "code=1"), lines.replace("parent=11", "parent=13")):
                        with self.assertRaises(RuntimeError):
                            parse(bad)
