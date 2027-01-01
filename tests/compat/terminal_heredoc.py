#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check interactive Terminal here documents on a clean standard-user desktop.

Use --before with the old Terminal to reproduce the missing output file.
Inspect the simple screenshot for the echoed line below the delimiter.
"""
from pathlib import Path
import re
import time

from common_base import ROOT, overlay
from guest_files import entry_types, metadata, read
from linux_gui import boot, parser
from run import check

TERMINAL = "Applications/Terminal.app/Terminal"
DOCS = "/Users/brian/Documents/"
NOTE = DOCS + "note.txt"
PIPE = DOCS + "pipe.txt"
EMPTY = DOCS + "empty.txt"
ALIAS = DOCS + "alias.txt"
EXPECTED = {ALIAS: b"E \nliteral $out\n", NOTE: b"hello\n", PIPE: b"first\n\nlast\n", EMPTY: b""}


def document(guest, name, command, lines, count=1, status=0):
    print(command, flush=True)
    guest.offset = guest.log.stat().st_size
    for line in (command, *lines, "E"):
        guest.enter(line)
    # Pipeline stages may exit in either order. Match every direct child
    # of this Terminal to its cat launch and require its own exit status.
    finished = guest.done.replace(rb"tid=\d+", rb"tid=(\d+)").replace(b"code=0 ", rb"code=(-?\d+) ")
    log = b"".join(guest.wait(finished, 30) for _ in range(count))
    launched = re.findall(rb"spawn: '/System/bin/cat' -> T(\d+) ", log)
    exits = re.findall(finished, log)
    check(len(set(launched)) == len(launched) == count and
          sorted(exits) == sorted((tid, str(status).encode()) for tid in launched),
          f"{name}: unexpected cat launches {launched} or exits {exits}")
    time.sleep(.8)
    guest.screenshot(name)
    print("PASS", name, exits, flush=True)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--terminal", type=Path)
    cli.add_argument("--anyui", type=Path, help="matching libanyui.so for older shared images")
    cli.add_argument("--before", action="store_true", help="require cat exit 1 and absent destination")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    terminal = args.terminal or args.build / "sysroot" / TERMINAL
    files = [(terminal.resolve(strict=True), "/" + TERMINAL)]
    if args.anyui:
        files.append((args.anyui.resolve(strict=True), "/Libraries/libanyui.so"))
    disk = args.output / "test.qcow2"
    overlay(args.base.resolve(strict=True), disk, files)
    try:
        check(all(value is None for value in entry_types(disk, EXPECTED).values()),
              "expected unused test paths")
        with boot(args, disk, fresh=True, online=False, standard_user=True) as guest:
            guest.delay = .07
            guest.open_terminal()
            document(guest, "file", f"cat > {NOTE} << E", ["hello"], status=int(args.before))
            if not args.before:
                document(guest, "pipe", f"cat << E | cat > {PIPE}", ["first", "", "last"], count=2)
                document(guest, "empty", f"cat << E > {EMPTY}", [])
                guest.enter("alias copyin=cat")
                guest.enter("out=" + ALIAS)
                document(guest, "alias", "copyin << 'E' > $out", ["E ", "literal $out"])
                document(guest, "simple", "cat << E", ["visible line"])
            guest.command("sync", expected_status=0)
        if args.before:
            check(entry_types(disk, [NOTE])[NOTE] is None, "old Terminal created the target")
            print("REPRO cat failed and the destination is missing")
        else:
            saved = read(disk, EXPECTED)
            check(saved == EXPECTED, f"wrong here-document bytes: {saved!r}")
            owners = metadata(disk, EXPECTED)
            check(all(owners[path].uid == 1000 for path in EXPECTED), "unexpected output owner")
            print("PASS UID 1000 and exact bytes", saved)
    finally:
        disk.unlink()


if __name__ == "__main__":
    main()
