"""Check Quick Search wrapping, edit, clarification and cancellation offline.

Use the stock 1024 x 768 desktop, DE keymap and a newly built image with
the bundled model. Only the guest snapshot receives generated test data.
"""
import argparse
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import options, desktop
from compat.run import check


def write(guest, text):
    keys = {" ": "spc", "ö": "semicolon", ".": "dot", "@": "alt_r-q", "y": "z", "z": "y"}
    for c in text:
        guest.key(("shift-" if c.isupper() else "") + keys.get(c.lower(), c.lower()))


def search_frame(guest, name):
    """Compare the wrapped text and caret, excluding desktop mouse position."""
    guest.screenshot(name)
    ppm = guest.log.with_name("query.ppm")
    guest.send(f'screendump "{ppm}"')
    try:
        pixels = ppm.read_bytes().partition(b"\n255\n")[2]
        check(len(pixels) == 1024 * 768 * 3, "Expected stock display")
        return b"".join(pixels[(y*1024+280)*3:(y*1024+725)*3] for y in range(290, 390))
    finally:
        ppm.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/test-runner-tasks")
    args = parser.parse_args()
    with desktop(args, memory_mib=3072) as (guest, mouse):
        checkpoint = guest.log.stat().st_size
        guest.key("alt-r")
        time.sleep(1)
        write(guest, "Öffne Terminal und danach eine unbekannte Anwendung mit langem Namen.")
        query = search_frame(guest, "original")
        guest.key("ret")
        time.sleep(5)
        guest.screenshot("ambiguous")
        mouse.drag(846, 145)
        time.sleep(.5)
        check(query == search_frame(guest, "edited"), "Wrapped text or caret changed")
        guest.key("ctrl-a")
        write(guest, "Mailkonto verwalten")
        guest.key("ret")
        time.sleep(.7)
        guest.screenshot("choice")
        mouse.drag(776, 100)
        time.sleep(.7)
        guest.screenshot("address")
        write(guest, "demo@example.invalid")
        guest.key("ret")
        time.sleep(4)
        guest.screenshot("confirm")
        mouse.drag(751, 172)
        guest.screenshot("history")
        guest.key("esc")
        time.sleep(1)
        guest.screenshot("cancelled")
        events = guest.log.read_bytes()[checkpoint:]
        check(b"runner: LibInfer step 1 -> Einrichten" in events, "Task did not resume")
        check(b"mailmcpd" not in events, "Provider ran without explicit approval")
        check(b"demo@example.invalid" not in events, "Private input logged")
        check(b"spawn: '/Applications/Terminal.app'" not in events, "Partial plan executed")
        check(b"cascade-killed" in events, "Cancellation did not stop pending worker")
        print("PASS re-edit, inline reply, cancellation and no partial actions")


if __name__ == "__main__":
    main()
