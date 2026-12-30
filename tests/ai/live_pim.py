"""Run only with the test-only pimtest binary on a fresh offline image."""
import argparse
from pathlib import Path
import re
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import options, desktop
from compat.run import check


def folder_drops(guest, mouse):
    """Use the second inbox row each time on the clean 1024x768 desktop."""
    for label, y in (("blank", 450), ("sent", 220), ("trash", 322)):
        mouse.drag(320, 303)
        time.sleep(.5)
        # Enter the folder tree near Sent and traverse it before release.
        with mouse.at(320, 303) as (move, press):
            press("left", True)
            try:
                for x, py in [(300, 290), (250, 245), (190, 220),
                              *[(100, n) for n in range(220, y, 17)], (100, y)]:
                    move(x, py)
                    time.sleep(.1)
            finally:
                press("left", False)
        time.sleep(.8)
        guest.screenshot(label)


def delete_selection(guest, mouse):
    """Leave focus on the unmarked fourth row, first alone and then in a range."""
    def modified(key, y):
        guest.send(f"sendkey {key} 1400")
        time.sleep(.25)
        mouse.drag(320, y)
        time.sleep(1.1)

    mouse.drag(320, 500)
    guest.screenshot("selected")
    modified("ctrl", 500)
    guest.key("delete")
    guest.screenshot("empty-delete")
    mouse.drag(320, 330)
    modified("shift", 500)
    guest.screenshot("range")
    modified("ctrl", 500)
    guest.screenshot("remaining")
    guest.key("delete")
    guest.screenshot("deleted")


def check_mailbox(guest, mouse, drops):
    mouse.drag(276, 148)  # Return from the tab to the mailbox.
    time.sleep(.6)
    guest.screenshot("inbox")
    if drops:
        folder_drops(guest, mouse)
    else:
        delete_selection(guest, mouse)
    for _ in range(3):  # Close both anyMail windows and Contacts to return to Terminal.
        guest.key("alt-f4")
        time.sleep(.8)
    mode = "drops" if drops else "delete"
    result = guest.command(f"pimtest verify-{mode}", expected_status=0)
    check(b"pim: mailbox verified" in result, "folder contents differ")
    print(f"PASS anyMail {mode} and stored message bodies")


def unified_inbox(guest, mouse):
    """Inspect sender, recipient and quoted text in the two reply captures."""
    mouse.drag(90, 155)
    guest.screenshot("combined")
    mouse.drag(320, 218)
    guest.screenshot("newer")
    for key, name in (("s", "star"), ("j", "older"), ("delete", "guard"),
                      ("r", "reply-east"), ("alt-f4", "back"), ("k", "return"),
                      ("r", "reply-west")):
        guest.key(key)
        time.sleep(.8)
        guest.screenshot(name)
    for _ in range(3):  # Reply, anyMail and Contacts.
        guest.key("alt-f4")
        time.sleep(.8)
    result = guest.command("pimtest verify-unified", expected_status=0)
    for account in (b"east", b"west"):
        check(account + b"@example.invalid UID 42 flags 0 original verified" in result,
              "unified mailbox readback failed")
    print("PASS stored messages and flags. Inspect unified inbox and reply captures.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_mutually_exclusive_group()
    actions.add_argument("--folder-drops", action="store_true")
    actions.add_argument("--delete-selection", action="store_true")
    actions.add_argument("--unified", action="store_true")
    options(parser, "build/test-live-pim")
    args = parser.parse_args()
    with desktop(args, memory_mib=3072) as (guest, mouse):
        guest.enter("pimtest unified" if args.unified else "pimtest")
        finished = guest.done.replace(b"code=0 ", rb"code=(\d+) ")
        for app, marker in [(b"contacts", b"pim: contacts verified"),
                            (b"anymail", b"pim: PASS")]:
            block = guest.wait(marker + rb"|\[permdialog\] entering event loop|" + finished, 30)
            if block.endswith(b"entering event loop"):
                ids = re.findall(rb"\[permdialog\] app_id='([^']+)'", block)
                check(ids == [b"com.anyos." + app], "unexpected permission prompt")
                time.sleep(.5)
                guest.allow()
                block += guest.wait(marker + b"|" + finished, 30)
            check(marker in block, f"missing {marker} in {guest.log}")
            if app == b"contacts":
                guest.screenshot(app.decode())
        block = guest.wait(finished, 15)
        check(re.search(finished, block)[1] == b"0", "pim test failed")
        if args.unified:
            unified_inbox(guest, mouse)
            return
        if b"anyMail: cached message opened" not in guest.log.read_bytes():
            guest.wait(rb"anyMail: cached message opened", 15)
        guest.screenshot("anymail")
        if args.folder_drops or args.delete_selection:
            check_mailbox(guest, mouse, args.folder_drops)
    print("PASS Contacts and anyMail desktop and data tools")


if __name__ == "__main__":
    main()
