#!/usr/bin/env python3
"""A kernel without ANYOS_VISIT_DRIVERS cannot try drivers from outside. One
without ANYOS_KEPT_DRIVERS as well does not even hold the key of the developer.
The build runs this after each kernel, with --open and --kept for the switches
that are on. Without a file it tests itself."""
from pathlib import Path
import sys

KEY = (Path(__file__).parents[2] / "drivers/module/visit.modulus").read_bytes()
# From trying.rs and stay.rs
TRIES = (b"the permission is for another visit", b"driver visit: tries ")
STAYS = (b"the permission is for another computer", b"/System/var/assist/drivers/list")


def wrong(kernel, tries, stays):
    out = []
    for parts, wanted in (((KEY,), tries or stays), (TRIES, tries), (STAYS, stays)):
        for part in parts:
            if (part in kernel) != wanted:
                name = "the key" if part is KEY else part.decode()
                out.append(("lacks " if wanted else "has ") + name)
    return out


def main():
    if len(sys.argv) == 1:
        assert len(KEY) == 384
        everything = {(False, False): (), (True, False): (KEY, *TRIES), (False, True): (KEY, *STAYS), (True, True): (KEY, *TRIES, *STAYS)}
        for switches, parts in everything.items():
            for others, theirs in everything.items():
                assert bool(wrong(b"x".join((b"abc", *theirs, b"def")), *switches)) == (switches != others)
            for part in parts:
                assert wrong(b"x".join(p for p in parts if p is not part), *switches)
        # The sources still hold what this looks for.
        text = b"".join((Path(__file__).parents[2] / "kernel/src/drivers/module" / f).read_bytes() for f in ("trying.rs", "stay.rs"))
        assert all(part in text for part in TRIES + STAYS)
        return
    if found := wrong(Path(sys.argv[1]).read_bytes(), "--open" in sys.argv, "--kept" in sys.argv):
        sys.exit(f"{sys.argv[1]}: with these switches the kernel wrongly {', '.join(found)}")


main()
