#!/usr/bin/env python3
"""A start image that Android would refuse in anyOS is noticed when it is built."""
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import axe_start_image

with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    fits, other = (b"oat\n\0concurrent-copying\0" + kind + b"\0debuggable\0false\0" for kind in (b"true", b"false"))
    assert axe_start_image.refused(folder) == ["boot.oat is missing"]
    (folder / "boot.oat").write_bytes(fits)
    (folder / "boot-framework.oat").write_bytes(fits)
    assert axe_start_image.refused(folder) == []
    (folder / "boot-framework.oat").write_bytes(other)
    assert axe_start_image.refused(folder) == ["boot-framework.oat was made for userfaultfd"]
    (folder / "boot-framework.oat").write_bytes(b"oat\n\0")
    assert axe_start_image.refused(folder) == []
    (folder / "boot.oat").write_bytes(b"oat\n\0")
    assert axe_start_image.refused(folder) == ["boot.oat does not say what it was made for"]
    try:
        axe_start_image.check(folder)
    except SystemExit:
        pass
    else:
        raise AssertionError("not noticed")
print("Android start image: PASS")
