"""Check the serial evidence of a two-boot desktop test, without opening a terminal.

On an English desktop with Android installed, download Editor from F-Droid in
Surf. Open the APK from Downloads in Finder or Surf, install it, type and save
a short test string, then close it. Open the same APK from the other place and
close the editor. Search for Editor in the Dock, start it and close it. Restart
anyOS and repeat the Dock launch. Capture the foreground window, search result
and saved text separately. The log cannot prove the click source or pixels.

Pass the installation and reboot logs in that order. Use a fresh test account
with no other Android apps running during the recording.
"""
import argparse
from pathlib import Path
import re


def verify(log, *, account, install):
    # The isolation check may log in another user after the measured session.
    log = log.partition(b"compositor: logged out")[0]
    identities = re.findall(rb"authenticated as ([^ (]+)\(uid=(\d+),", log)
    if len(identities) != 1 or identities[0][0] != account.encode():
        raise ValueError("expected one login by the selected user")
    root = identities[0][1] == b"0"
    if root != (account == "root"):
        raise ValueError("unexpected account ID")
    log = log[log.index(b"authenticated as "):]
    home = b"/System/axe" if root else b"/Users/" + account.encode()
    bundle = home + b"/Applications/Editor.app"
    package = b"org.billthefarmer.editor"
    lifecycle = [b"AXE_BIND " + package, b"AXE_WINDOW_READY 420x629", b"AXE_WINDOW_CLOSED 0"]
    expected = []
    if install:
        expected = [b"AXE_LOCAL_CONFIRM " + package, b"AXE_FINDER_PUBLISHED " + package,
                    b"AXE_LOCAL_SAVED " + package] + lifecycle
        repeats = log.count(b"AXE_LOCAL_SAME ")
        if not repeats:
            raise ValueError("no second open from Downloads")
        expected += ([b"AXE_LOCAL_SAME " + package] + lifecycle) * repeats
    expected += [bundle] + lifecycle
    events = []
    for match in re.finditer(
        rb"spawn: '([^'\r\n]*/Editor\.app)' -> T\d+ |"
        rb"\b(AXE_BIND [^\s]+) |\b(AXE_(?:LOCAL_\w+|FINDER_PUBLISHED|WINDOW_READY|WINDOW_CLOSED)[^\r\n]*)\r?\n",
        log,
    ):
        events.append(next(value for value in match.groups() if value is not None))
    if events != expected:
        raise ValueError("unexpected installation, bundle path or Android lifecycle")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("account")
    cli.add_argument("installation", type=Path)
    cli.add_argument("reboot", type=Path)
    args = cli.parse_args()
    verify(args.installation.read_bytes(), account=args.account, install=True)
    verify(args.reboot.read_bytes(), account=args.account, install=False)
    print("PASS Editor installation, reopening and personal launcher before and after restart")
