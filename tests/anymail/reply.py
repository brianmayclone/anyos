"""Exercise Ctrl+Enter with the bundled sample mailbox on a fresh offline guest."""
from pathlib import Path
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    disk = args.output / "vm.qcow2"
    overlay(ROOT / "build/common-base/clean", disk, [])
    qmp = str(args.output / "mouse")
    with boot(args, disk, online=False, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def click(x, y):
            mouse((x, y), "left-down", "left-up")
            time.sleep(.6)

        guest.enter("/Applications/anyMail.app")
        guest.wait(rb"\[permdialog\] app_id='com.anyos.anymail'")
        guest.wait(rb"\[permdialog\] entering event loop")
        time.sleep(.6)
        guest.allow()
        guest.wait(rb"first_present tid=[0-9]+ win=[0-9]+ size=564x404")
        time.sleep(1)
        click(370, 550)
        guest.wait(rb"testmaild: tcp_listen")
        time.sleep(10)
        click(318, 215)
        time.sleep(3)
        guest.key("ctrl-r")
        time.sleep(2)
        guest.text("First line")
        guest.key("ret")
        guest.text("Second line")
        guest.screenshot("reply")
        guest.key("ctrl-ret")
        guest.wait(rb"testmaild: -> 250 OK message accepted", 20)
        time.sleep(3)
        click(95, 220)
        time.sleep(2)
        click(318, 215)
        guest.screenshot("sent")

        # A fresh compose window has no recipient. Its body must stay editable.
        guest.key("ctrl-n")
        time.sleep(2)
        click(180, 196)
        guest.text("Keep draft")
        guest.screenshot("before")
        guest.key("ctrl-ret")
        time.sleep(1)
        guest.screenshot("rejected")
        guest.key("ret")
        time.sleep(1)
        guest.text(" editable")
        guest.screenshot("after")
        log = guest.log.read_bytes()
        for marker in (b"testmaild: SMTP connection accepted", b"testmaild: <- DATA",
                       b"testmaild: -> 250 OK message accepted"):
            check(log.count(marker) == 1, f"expected one {marker!r}")
    print("PASS one local SMTP transaction. Inspect reply, sent and rejected draft images.")


if __name__ == "__main__":
    main()
