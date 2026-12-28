"""A rule that calls cargo must read the list of sources that cargo writes.
Without it a change in a library leaves old programs in an existing build folder."""
import os
import re
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def rules(text):
    """The rules that build one crate with cargo."""
    return [r for r in re.findall(r"add_custom_command\(.*?\n\s*\)\n", text, re.S) if "--manifest-path" in r]


found = 0
for name in ("KernelBoot", "UserPrograms"):
    for rule in rules((ROOT / f"cmake/{name}.cmake").read_text()):
        found += 1
        what = re.search(r"COMMENT (.*)", rule)[1]
        assert re.search(r'DEPFILE "?\S+(\.d"?|LIB_D\})\n', rule), f"{name}.cmake, {what}: no DEPFILE"
assert found >= 14, f"only {found} rules found"
print(f"{found} cargo rules know their sources")

# The check before a release names a program that is older than one of its sources.
sys.path.insert(0, str(ROOT / "scripts"))
import check_built

with tempfile.TemporaryDirectory(prefix="built ") as folder:
    build = Path(folder).resolve()
    out = build / "kernel/x86_64-anyos/release"
    out.mkdir(parents=True)
    source, program, result = build / "lib.rs", out / "desktopd.elf", build / "sysroot/System/Desktop"
    result.parent.mkdir(parents=True)
    for at, path in enumerate((source, program, result), 1):
        path.write_text("x")
        os.utime(path, (at, at))
    (out / "desktopd.d").write_text(f"{program}: {source}\n".replace("built ", "built\\ "))
    check_built.made_of = lambda *_: [(program, result)]
    assert check_built.check(build) == (1, [])
    os.utime(source, (9, 9))
    count, wrong = check_built.check(build)
    assert count == 1 and len(wrong) == 1 and "desktopd.elf is older than" in wrong[0], wrong
    os.utime(program, (10, 10))
    assert ["sysroot/System/Desktop is older than" in w for w in check_built.check(build)[1]] == [True]
print("old programs are found before a release")
