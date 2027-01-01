# SPDX-License-Identifier: MIT
"""Maker and model of the board that the card of a register model sits on.

ANYOS_TEST_BOARD=VENDOR:MODEL gives those of a real one. Otherwise it is that of QEMU.
"""
import os
import re


def board(text=None):
    text = os.environ.get("ANYOS_TEST_BOARD", "1af4:1100") if text is None else text
    if not re.fullmatch("[0-9a-fA-F]{4}:[0-9a-fA-F]{4}", text):
        raise SystemExit("ANYOS_TEST_BOARD is not like 1af4:1100")
    return tuple(int(part, 16) for part in text.split(":"))
