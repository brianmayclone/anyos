"""Screenshots for comparing installed Store icons on the stock desktop."""

import re
import time


def installed_icons(guest, click, mouse, query, *, personal=False):
    """Capture the installed icon in the launcher and Finder for visual comparison."""
    click(332, 724)
    mouse((948, 110))  # Keep the Dock tooltip off the selected Finder row.
    time.sleep(1)
    guest.text(query)
    time.sleep(1)
    guest.screenshot("launcher")
    guest.key("esc")
    time.sleep(1)
    guest.open_terminal()
    folder = '"$HOME/Applications"' if personal else "/applications"
    guest.enter(f"/applications/finder.app/finder {folder}")
    launch = rb"spawn: '/applications/finder\.app/finder' -> T(\d+) "
    tid = re.search(launch, guest.wait(launch, 45))[1]
    guest.wait(rb"first_present tid=" + tid + rb" win=\d+ size=", 45)
    time.sleep(2)
    guest.text(query)
    time.sleep(1)
    guest.screenshot("finder")
