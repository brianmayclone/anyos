# SPDX-License-Identifier: MIT
"""When a run of card.py ends by itself."""
import card

DRAWN = b"NT display: the card draws, proven by reading its memory\n"
SHOWN = b"NT display: test picture 1920x1080 handed over, moved by 0\n"
assert card.over(DRAWN, False)
assert not card.over(DRAWN, True), "the picture on the monitor comes after the proof"
for partial in (SHOWN[:-2], SHOWN[:-1], SHOWN[:-1] + b"\r"):
    assert not card.over(DRAWN + partial, True), "the displacement line is still arriving"
assert card.over(DRAWN + SHOWN, True)
assert card.over(DRAWN + SHOWN[:-1] + b"\r\n", True)
assert card.over(DRAWN + b"NT display: no test picture, no mode\n", True)
for monitor in (False, True):
    assert card.over(b"NT display: no 3D with this card\n", monitor)
    assert not card.over(b"NT display: test picture, steps 0 (ms:what): 9:work 1 to 0\n", monitor)
print("PASS card_over")
