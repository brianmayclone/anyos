#!/usr/bin/env python3
"""Installs a Mac program from the App Store, opens it there and removes it.
Downloads Transmission from its maker. Takes the options of mxe_app.py; without
--base it uses the newest shared image. Give --file SOURCE=TARGET to try a new Store."""
from pathlib import Path
import subprocess
import sys
import tempfile

STEPS = r"""
wait 4
key alt-r
wait 1
type "app store"
expect "PERM_NEEDED for '/Applications/App Store.app'" 30
wait 1
key ret
expect "spawn: '/Applications/App Store.app' -> T" 30
wait 20
# macOS in the sidebar, its second page, Transmission
click 100 284
wait 1
click 954 155
wait 1
shot list
click 925 426
wait 1
shot page
click 329 489
expect "spawn: '/System/bin/mxe' -> T" 20
wait 3
shot approval
click 620 505
wait 5
shot progress
expect "/Applications/Transmission.app" 120
wait 6
shot installed
click 925 426
expect "PERM_NEEDED for '/Applications/Transmission.app'" 30
wait 1
key ret
wait 15
shot running
key ctrl-q
wait 4
shot quit
# the page of the program, Remove
click 726 409
wait 1
shot page2
click 453 489
wait 3
click 620 505
expect "Removed /Applications/Transmission.app|/Applications/.mxe-" 60
wait 5
shot removed
"""

with tempfile.NamedTemporaryFile("w", suffix=".steps") as steps:
    steps.write(STEPS)
    steps.flush()
    sys.exit(subprocess.run([sys.executable, Path(__file__).with_name("mxe_app.py"), "--online", *sys.argv[1:], steps.name]).returncode)
