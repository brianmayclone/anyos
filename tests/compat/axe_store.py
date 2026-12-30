"""The App Store on the stock English 1024x768 desktop, shared by the Android Store tests.

All positions in the Store are here. After a change of its layout check them
with the pictures "store", "found" and "detail".
"""
import re
import time

SEARCH = (120, 105)
FIRST_ACTION, FIRST_TITLE = (552, 210), (377, 196)
DETAIL_ACTION = (896, 167)
BACK = (278, 94)
# Apps open upright, some then turn their window to landscape.
CLOSE_APP, CLOSE_WIDE = (316, 51), (33, 115)


class Store:
    def __init__(self, guest, mouse):
        self.guest, self.mouse = guest, mouse

    def click(self, x, y):
        self.mouse((x, y), "left-down", "left-up", (804, 410))
        time.sleep(.6)

    def open(self):
        guest = self.guest
        guest.key("alt-r")
        guest.wait(rb"first_present tid=.*size=580x64")
        time.sleep(.4)
        guest.enter("app store")
        guest.wait(rb"PERM_NEEDED for '/Applications/App Store.app'")
        time.sleep(1)
        guest.allow()
        guest.wait(rb"first_present tid=.*size=964x\d+")
        time.sleep(2)
        guest.screenshot("store")

    def install(self, search, package):
        """Install the first hit. Returns the log since the click."""
        guest = self.guest
        self.click(*SEARCH)
        for key in search:
            guest.key(key)
        time.sleep(1)
        guest.screenshot("found")
        self.click(*FIRST_ACTION)
        # Allow the initial gallery downloads to finish rebuilding the detail page.
        time.sleep(5)
        guest.screenshot("detail")
        self.click(*DETAIL_ACTION)
        time.sleep(1)
        guest.screenshot("pressed")
        log = guest.wait(rb"AXE-PROGRESS [0-9]+ Receiving package data", 90)
        guest.screenshot("install")
        # Updating one catalog row does not print the full catalog again.
        published = rb"AXE_FINDER_PUBLISHED " + re.escape(package.encode()) + rb"\r?\n"
        # A cold signed catalog alone can take more than four minutes.
        # Keep the stall limit, allowing up to 15 minutes while AXE progresses.
        deadline = time.monotonic() + 900
        chunks = [log]
        while True:
            chunk = guest.wait(published + rb"|AXE-PROGRESS \d+ ", min(240, deadline - time.monotonic()))
            chunks.append(chunk)
            if re.search(published, chunk):
                break
        log = b"".join(chunks)
        time.sleep(2)
        guest.screenshot("installed-detail")
        # Installation keeps the selected edition open. Return to the results
        # so launch, repeat launches and the Get/Open comparison use the row.
        self.click(*BACK)
        guest.screenshot("installed")
        return log

    def launch(self, seconds=90):
        """Open the installed first hit. The first time anyOS asks for its rights."""
        guest = self.guest
        self.click(*FIRST_ACTION)
        log = guest.wait(rb"PERM_NEEDED for '.*\.app'|AXE_WINDOW_READY", seconds)
        if not re.search(rb"AXE_WINDOW_READY", log):
            time.sleep(1.5)
            guest.screenshot("permission")
            guest.allow()
            log += guest.wait(rb"AXE_WINDOW_READY", seconds)
        return log

    def close(self, marker=rb"AXE_WINDOW_CLOSED 0", seconds=40, *, wide=False):
        self.click(*(CLOSE_WIDE if wide else CLOSE_APP))
        return self.guest.wait(marker, seconds)
