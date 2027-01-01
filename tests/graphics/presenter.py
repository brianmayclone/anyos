#!/usr/bin/env python3
"""Pictures of anyPresenter in the stock image: templates, editor, show, menus.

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
    args = parser.parse_args()
    with desktop(args) as (guest, mouse):
        def shot(name, pause=1.0):
            time.sleep(pause)
            guest.screenshot(name)

        mouse.drag(590, 58)
        guest.enter("open /Applications/anyPresenter.app")
        guest.wait(rb"first_present tid=\d+ win=\d+", 30)
        shot("1-templates", 4)
        guest.key("esc")
        shot("2-editor")
        guest.key("tab")
        guest.key("ret")
        guest.text("anyOS zeigt Folien")
        shot("3-title")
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
        shot("4-list")
        guest.key("f5")
        shot("5-show", 3)
        guest.key("spc")
        shot("6-show-next", 2)
        guest.key("spc")
        shot("7-show-end")
        guest.key("esc")
        shot("8-back", 2)


if __name__ == "__main__":
    main()
