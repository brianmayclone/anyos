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
key tab
key ret
expect "spawn: '/Applications/App Store.app' -> T" 30
wait 20
# Search across sources. The tested Mac version precedes the Debian editions.
click 120 105
text "transmission"
wait 2
shot list
click 552 205
wait 1
shot page
click 896 167
expect "spawn: '/System/bin/mxe' -> T" 20
wait 3
shot approval
click 620 505
wait 5
shot progress
expect "/Applications/Transmission.app" 120
wait 6
shot installed
# Open the installed edition in the same header.
click 896 167
expect "PERM_NEEDED for '/Applications/Transmission.app'" 30
wait 1
key tab
key ret
wait 15
shot running
key ctrl-q
wait 4
shot quit
# The three edition cards put Remove below the fold on this screen.
wheel 800 420 down 40
wait 1
shot page2
click 760 580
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
