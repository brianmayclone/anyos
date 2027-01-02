"""After an update, the programs of the removed Rust compiler go: only files of
a release, and only links that lead to them. Takes a base that still has them."""
import hashlib
import re
from pathlib import Path
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser

BIN = "/System/bin"


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--sysupdate", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    base = args.base.resolve(strict=True)

    def line(name):
        data = (base / f"sysroot/System/bin/{name}").read_bytes()
        return f"{hashlib.sha256(data).hexdigest()}\t{len(data)}\t{BIN}/{name}\n"

    retired = args.output / "retired-files"
    retired.write_text("# Test\n" + line("ccargo") + line("crust"))
    changed = args.output / "ccargo"
    changed.write_bytes(b"changed by its owner")
    disk = args.output / "test.qcow2"
    overlay(base, disk, [(args.sysupdate.resolve(strict=True), f"{BIN}/sysupdate"),
                         (retired, "/System/retired-files"), (changed, f"{BIN}/ccargo")])
    with boot(args, disk, fresh=True, online=False, cpus=2) as guest:
        def names():
            # Without the colors of links.
            found = re.sub(rb"\x1b\[[0-9;]*m", b"", guest.command(f"ls {BIN}")).decode(errors="replace").split()
            return {n for n in ("crust", "ccargo", "anyrc", "acargo", "rustc", "cargo", "ls") if n in found}

        def expect(what, wanted):
            # svc runs this at the start, and the terminal can be faster.
            for _ in range(30):
                if (found := names()) == wanted:
                    print("PASS", what, flush=True)
                    return
                time.sleep(1)
            raise AssertionError(f"{what}: {sorted(found)}, expected {sorted(wanted)}")

        expect("changed program and its links stay", {"ccargo", "acargo", "cargo", "ls"})
        # The owner removes the program and uses one of the names.
        guest.command(f"rm {BIN}/ccargo {BIN}/cargo && ln -s ls {BIN}/cargo && echo '# again' >> /System/retired-files")
        guest.command("sysupdate retire")
        expect("a link of somebody else stays", {"cargo", "ls"})


if __name__ == "__main__":
    main()
