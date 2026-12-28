#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Every licence text in the sources is named in cmake/Licenses.cmake.

A new one needs a line there: either it goes into the image, or the line says
why not. What lies in sysroot/ is in the image already.
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST = "cmake/Licenses.cmake"
TEXT = re.compile(r"(licen[sc]e|copying|copyright|notice|patents|third-party)[^/]*$", re.I)
CODE = (".rs", ".java", ".m", ".c", ".h", ".py", ".js", ".ts", ".cpp", ".cmake")


def entries(text, name):
    part = re.search(rf"set\({name}\n(.*?)\n\)", text, re.S)[1]
    return [tuple(line.split("|", 1)) for line in re.findall(r'"([^"]+)"', part)]


def problems(files, text):
    shipped, other = entries(text, "ANYOS_LICENSES"), entries(text, "ANYOS_LICENSES_ELSEWHERE")
    named = [file for _, file in shipped] + [file for file, _ in other]
    found = {f for f in files if TEXT.match(f.rsplit("/", 1)[-1]) and not f.startswith("sysroot/") and not f.endswith(CODE)}
    bad = [f"{f}: a licence text without a line" for f in sorted(found - set(named))]
    bad += [f"{f}: named, but not in the sources" for f in sorted(set(named) - set(files))]
    bad += [f"{f}: named twice" for f in sorted({f for f in named if named.count(f) > 1})]
    targets = [(name, file.rsplit("/", 1)[-1]) for name, file in shipped]
    return bad + [f"{'/'.join(t)}: two texts for one place" for t in sorted({t for t in targets if targets.count(t) > 1})]


def main():
    text = (ROOT / LIST).read_text()
    files = subprocess.run(["git", "ls-files", "-co", "--exclude-standard", "-z"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\0")
    files = [f for f in files if (ROOT / f).is_file()]
    # The check itself: a new text and a missing one are noticed.
    assert problems([*files, "third_party/new/LICENSE"], text) != problems(files, text)
    assert problems([f for f in files if f != "third_party/uacpi/LICENSE"], text) != problems(files, text)
    if bad := problems(files, text):
        sys.exit("\n".join(bad) + f"\nSee {LIST}.")
    print(f"Licences: {len(entries(text, 'ANYOS_LICENSES'))} texts go into the image.")


main()
