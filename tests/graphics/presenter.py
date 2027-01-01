#!/usr/bin/env python3
"""Pictures of anyPresenter in the stock image: templates, editor, show, saving.

python3 tests/graphics/presenter.py --image build/anyos-uefi.img
"""
import argparse
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def main():
    parser = argparse.ArgumentParser()
    options(parser, "build/presenter")
    parser.add_argument("--crash", action="store_true", help="end the program hard and restore its copy")
    args = parser.parse_args()
    with desktop(args) as (guest, mouse):
        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot(name)

        def start(*path):
            guest.enter(" ".join(("open /Applications/anyPresenter.app", *path)))
            guest.wait(rb"first_present tid=\d+ win=\d+", 30)

        # Close the invitation of LXE and go back to Terminal.
        mouse.drag(590, 58)
        mouse.drag(430, 430)
        start()
        shot("01-templates", 4)
        guest.key("esc")
        shot("02-editor")
        guest.key("tab")
        guest.key("ret")
        guest.text("anyOS zeigt Folien")
        shot("03-title")
        guest.key("esc")
        guest.key("esc")
        guest.key("ctrl-m")
        guest.key("tab")
        guest.key("ret")
        guest.text("Drei Punkte")
        guest.key("esc")
        guest.key("tab")
        guest.key("ret")
        for line in ("eins", "zwei", "drei"):
            guest.text(line)
            guest.key("ret")
        shot("04-list")
        guest.key("f5")
        shot("05-show", 3)
        guest.key("spc")
        shot("06-show-next", 2)
        guest.key("spc")
        shot("07-show-end")
        guest.key("esc")
        shot("08-back", 2)
        guest.key("ctrl-s")
        shot("09-save", 2)
        guest.key("esc")
        # The copy is written ten seconds after a change at the latest.
        time.sleep(12)
        if args.crash:
            guest.key("ctrl-alt-t")
            shot("10-terminal", 3)
            guest.enter("ls -l /Users/*/.config/anypresenter/unsaved")
            guest.enter("kill -9 $(ps | grep -i anypresenter | head -1 | awk '{print $1}')")
            shot("11-killed", 2)
            start()
            shot("12-restore", 4)
            guest.key("ret")
            shot("13-restored", 3)


if __name__ == "__main__":
    main()
