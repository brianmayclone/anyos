# SPDX-License-Identifier: MIT
"""Check QEMU intel-hda command and response ring traces."""
import unittest

from hda_commands import check_power, completed, recovered


ENABLE = "intel-hda: write RIRBCTL         : 0x3 (ff)"
STOP = "intel-hda: st #4: stop 1"


def command(pointer, verb=0x000f0000, extra=0):
    return [
        f"intel-hda: write CORBWP          : {pointer:#x} (ffff)",
        f"intel-hda: intel_hda_corb_run: [rp {pointer:#x}] verb 0x{verb:08x}",
        f"intel-hda: intel_hda_response: [wp {pointer:#x}] response 0x1af40022, extra {extra:#x}",
        f"intel-hda: read  RIRBWP          : {pointer:#x} (ffff)",
        "intel-hda: write RIRBSTS         : 0x5 (ff)",
    ]


class PowerTest(unittest.TestCase):
    def test_only_d0_allowed_on_any_node(self):
        for node in (1, 4, 127):
            verb = (node << 20) | 0x70500
            check_power(command(1, verb), queried=False)
            for state in (1, 2, 3, 4, 0x83):
                with self.subTest(node=node, state=state), self.assertRaises(ValueError):
                    check_power(command(1, verb | state), queried=False)

    def test_require_the_matching_empty_capability_reply(self):
        query = command(2, 0x001f000f)
        valid = query.copy()
        valid[2] = valid[2].replace("0x1af40022", "0x0")
        check_power(valid, queried=True)
        for bad in ([], query, valid[:2], valid[:2] + command(3), valid * 2,
                    valid[:2] + [valid[2].replace("wp 0x2", "wp 0x3")],
                    valid[:2] + [valid[2].replace("extra 0x0", "extra 0x1")]):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                check_power(bad, queried=True)
        with self.assertRaises(ValueError):
            check_power(valid, queried=False)


class CommandTest(unittest.TestCase):
    def test_select_stream_stop(self):
        lines = [ENABLE, STOP] + command(1) + ["st #0: stop 2"] + command(2, 0x004b2000)
        self.assertEqual(completed(lines, stream=0), (2, [0x004b2000]))
        self.assertEqual(completed(lines), (2, [0x000f0000, 0x004b2000]))

    def test_unread_power_reply_requires_reset_and_fresh_enumeration(self):
        before = [ENABLE] + command(1)
        query = command(2, 0x001f000f)[:3]
        query[2] = query[2].replace("0x1af40022", "0x0")
        reset = ["write CORBCTL : 0x0", "write RIRBCTL : 0x0",
                 "read  CORBCTL : 0x0", "read  RIRBCTL : 0x0", "write RIRBSTS : 0x5",
                 "write GCTL : 0x0", "read  GCTL : 0x0", "write GCTL : 0x1",
                 "read  GCTL : 0x1", "write CORBCTL : 0x0", "write CORBWP : 0x0",
                 "write CORBCTL : 0x2", "write RIRBCTL : 0x0", ENABLE]
        after = command(1) + [STOP] + command(2, 0x004b2000)
        busy = ["read  CORBCTL : 0x2", "read  RIRBCTL : 0x0"]
        delayed = before + query + reset[:2] + busy * 999 + reset[2:] + after
        self.assertEqual(recovered(delayed), (3, [0x004b2000]))
        with self.assertRaises(ValueError):
            recovered(before + query + reset[:2] + busy * 1000 + reset[2:] + after)
        for readings in [busy, ["read  CORBCTL : 0x0", "read  RIRBCTL : 0x2"]]:
            with self.assertRaises(ValueError):
                recovered(before + query + reset[:2] + readings + reset[4:] + after)
        trace = before + query + reset + after
        self.assertEqual(recovered(trace), (3, [0x004b2000]))
        capture = ["st #0: stop 2" if line == STOP else line for line in trace]
        self.assertEqual(recovered(capture, stream=0), (3, [0x004b2000]))
        with self.assertRaises(ValueError):
            completed(trace)
        for i in range(len(query + reset)):
            section = query + reset
            with self.subTest(missing=i), self.assertRaises(ValueError):
                recovered(before + section[:i] + section[i + 1:] + after)
        for extra in [command(2)[3:], command(3), query]:
            with self.assertRaises(ValueError):
                recovered(before + query + extra + reset + after)
        for wrong in [command(2), command(1, 0x004b2000)]:
            with self.assertRaises(ValueError):
                recovered(before + query + reset + wrong)

    def test_only_verbs_after_last_output_stop(self):
        lines = ["intel-hda: write CORBWP          : 0x0 (ffff)", ENABLE]
        lines += command(1) + [STOP] + command(2, 0x000f0004) + [STOP]
        lines += command(3, 0x004b2000)
        lines += ["intel-hda: st #0: stop 2"]
        last = command(4, 0x001f0005)
        lines += last[:3] + [
            "intel-hda: intel_hda_response: rirb count reached (1)",
            "intel-hda: intel_hda_update_irq: level 0 [msi]",
            "intel-hda: intel_hda_corb_run: corb ring empty",
        ] + last[3:]
        self.assertEqual(completed(lines), (4, [0x004b2000, 0x001f0005]))

    def test_ring_wraps_to_zero_then_one(self):
        lines = [ENABLE]
        for pointer in range(1, 256):
            lines += command(pointer)
        lines.append(STOP)
        self.assertEqual(completed(lines + command(0) + command(1, 0x004b2000)),
                         (257, [0x000f0000, 0x004b2000]))
        for pointer in (1, 255, 256):
            with self.subTest(pointer=pointer), self.assertRaises(ValueError):
                completed(lines + command(pointer))

    def test_missing_duplicated_or_swapped_steps(self):
        first = command(1)
        for i in range(5):
            for copies in (0, 2):
                bad = first[:i] + [first[i]] * copies + first[i + 1:]
                with self.subTest(step=i, copies=copies), self.assertRaises(ValueError):
                    completed([ENABLE, STOP] + bad + command(2))
        for i in range(4):
            bad = first.copy()
            bad[i], bad[i + 1] = bad[i + 1], bad[i]
            with self.subTest(swapped=i), self.assertRaises(ValueError):
                completed([ENABLE, STOP] + bad)

    def test_wrong_ring_position_or_acknowledgement(self):
        for i in range(4):
            bad = command(1)
            bad[i] = command(2)[i]
            with self.subTest(step=i), self.assertRaises(ValueError):
                completed([ENABLE, STOP] + bad)
        bad = command(1)
        bad[-1] = "intel-hda: write RIRBSTS         : 0x1 (ff)"
        with self.assertRaises(ValueError):
            completed([ENABLE, STOP] + bad)

    def test_unsolicited_or_foreign_codec(self):
        for verb, extra in [(0x000f0000, 0x10), (0x000f0000, 1),
                            (0x100f0000, 0), (0x100f0000, 1)]:
            with self.subTest(verb=verb, extra=extra), self.assertRaises(ValueError):
                completed([ENABLE, STOP] + command(1, verb, extra))

    def test_empty_or_incomplete_end(self):
        for lines in ([], [ENABLE], [ENABLE, STOP], [STOP] + command(1)):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                completed(lines)
        for length in range(1, 5):
            with self.subTest(length=length), self.assertRaises(ValueError):
                completed([ENABLE, STOP] + command(1) + command(2)[:length])


if __name__ == "__main__":
    unittest.main()
