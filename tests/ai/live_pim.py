"""Run only with the test-only pimtest binary on a fresh offline image."""
import argparse
from pathlib import Path
import re
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import options, desktop
from compat.run import check


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/test-live-pim")
    args = parser.parse_args()
    with desktop(args, memory_mib=3072) as (guest, _):
        guest.enter("pimtest")
        finished = guest.done.replace(b"code=0 ", rb"code=(\d+) ")
        for app, marker in [(b"contacts", b"pim: contacts verified"),
                            (b"anymail", b"pim: PASS")]:
            block = guest.wait(marker + rb"|\[permdialog\] entering event loop|" + finished, 30)
            if block.endswith(b"entering event loop"):
                ids = re.findall(rb"\[permdialog\] app_id='([^']+)'", block)
                check(ids == [b"com.anyos." + app], "unexpected permission prompt")
                time.sleep(.5)
                guest.key("ret")
                block += guest.wait(marker + b"|" + finished, 30)
            check(marker in block, f"missing {marker} in {guest.log}")
            if app == b"contacts":
                guest.screenshot(app.decode())
        block = guest.wait(finished, 15)
        check(re.search(finished, block)[1] == b"0", "pim test failed")
        if b"anyMail: cached message opened" not in guest.log.read_bytes():
            guest.wait(rb"anyMail: cached message opened", 15)
        guest.screenshot("anymail")
    print("PASS Contacts and anyMail desktop and data tools")


if __name__ == "__main__":
    main()
