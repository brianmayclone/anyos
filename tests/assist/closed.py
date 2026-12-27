#!/usr/bin/env python3
"""A kernel without ANYOS_VISIT_DRIVERS holds neither the key of the developer
nor the code that loads a driver from outside. The build runs this after each
kernel, --open for one with the switch. Without a file it tests itself."""
from pathlib import Path
import sys

KEY = (Path(__file__).parents[2] / "drivers/module/visit.modulus").read_bytes()
# From permit.rs and trying.rs
CODE = (b"anyOS visit driver v1", b"the permission is for another visit", b"driver visit: tries ")


def wrong(kernel, open_):
    found = [name for name, part in (("the key", KEY), *((p.decode(), p) for p in CODE)) if part in kernel]
    if open_:
        return [] if len(found) == 1 + len(CODE) else ["only " + ", ".join(found or ["nothing"])]
    return found


def main():
    if len(sys.argv) == 1:
        assert len(KEY) == 384
        parts = [KEY, *CODE]
        assert not wrong(b"kernel" * 100, False) and wrong(b"kernel" * 100, True)
        assert not wrong(b"x".join(parts), True)
        assert all(wrong(b"abc" + part + b"def", False) for part in parts)
        # The sources still hold what this looks for.
        text = b"".join((Path(__file__).parents[2] / f).read_bytes()
                        for f in ("drivers/module/permit.rs", "kernel/src/drivers/module/trying.rs"))
        assert all(part in text for part in CODE)
        return
    open_ = "--open" in sys.argv
    if found := wrong(Path(sys.argv[1]).read_bytes(), open_):
        sys.exit(f"{sys.argv[1]}: a kernel {'with' if open_ else 'without'} ANYOS_VISIT_DRIVERS has {', '.join(found)}")


main()
