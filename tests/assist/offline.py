#!/usr/bin/env python3
"""Without a network and without a ticket the app changes nothing: anyOS starts
and signs in as usual, the app says that there is no connection, and the next
start is an ordinary one. Same --image as window.py, any relay."""
import time

from window import APP, APPROVE, NAME, PRIMARY, boot, check, parser, pointer, starts


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    args.adjust_qemu = lambda cmd: [c for c in cmd if c != "-no-reboot"]
    socket = str(out / "qmp")
    with boot(args, args.image, qmp=socket, online=False, standard_user=True, fresh=True) as guest:
        try:
            guest.open_terminal()
            guest.enter(f'"{APP}/{NAME}" &')
            time.sleep(5)
            with pointer(guest, socket) as mouse:
                def click(place):
                    mouse(place, "left-down", "left-up", (804, 700))
                    time.sleep(.6)

                click(PRIMARY)
                guest.wait(rb"ASSIST Power", 20)
                time.sleep(1)
                guest.screenshot("power")
                click(PRIMARY)
                guest.wait(rb"ASSIST Number", 20)
                guest.text("123456789012")
                click(PRIMARY)
                guest.wait(rb"ASSIST Asking", 20)
                time.sleep(2)
                click(APPROVE)
                guest.wait(rb"ASSIST Over\(NoNetwork\)", 90)
                time.sleep(1)
                guest.screenshot("no-network")
            guest.send("system_reset")
            starts(guest)
            guest.wait_login_ready()
            time.sleep(1)
            guest.screenshot("sign-in")
        except Exception:
            guest.screenshot("failed")
            raise
    check(b"driver visit" not in guest.log.read_bytes() and b"instead of the sign-in" not in guest.log.read_bytes(), "there was a visit")
    print("PASS see the pictures")


if __name__ == "__main__":
    main()
