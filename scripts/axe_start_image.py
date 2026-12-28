"""The code that Android translates in advance has to fit the memory management it gets in anyOS.

Android has two kinds. One needs userfaultfd, which the kernel of anyOS does not have, so the runtime always
takes the other. It then refuses every file that was made for the first kind and goes on without it. Nothing
breaks and nothing is reported to the user, but apps start about half as fast."""
from pathlib import Path

KEY = b"concurrent-copying\0"


def refused(framework):
    """The files of a folder like system/framework/x86_64 that the runtime in anyOS would not use."""
    files = sorted(Path(framework).glob("boot*.oat"))
    if not any(file.name == "boot.oat" for file in files):
        return ["boot.oat is missing"]
    wrong = []
    for file in files:
        with file.open("rb") as image:
            head = image.read(1 << 20)
        at = head.find(KEY)
        if at < 0:
            if file.name == "boot.oat":  # it speaks for the others
                wrong.append(f"{file.name} does not say what it was made for")
        elif not head.startswith(b"true\0", at + len(KEY)):
            wrong.append(f"{file.name} was made for userfaultfd")
    return wrong


def check(framework):
    wrong = refused(framework)
    if wrong:
        raise SystemExit("AXE: the start image does not fit anyOS: " + ", ".join(wrong))
