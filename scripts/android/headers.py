#!/usr/bin/env python3
"""Projects of Android that give the result only header files.

headers.py OUTPUT    the folder of the product, as ANYOS_ANDROID_OUTPUT

The license descriptions of Android's build name the libraries of a part, not the header files that it
includes. This reads from the notes of ninja what was really read, and names every project that no
description has. Such a project belongs into HEADERS of scripts/android_licenses.py. Run it after a
change of the version of Android. It takes some minutes.
"""
from pathlib import Path
import functools
import re
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import android_licenses
import build_android

# Other parts of these are named, and they have one license.
SAME = ("art/", "bionic/", "system/core/", "system/media/", "system/security/")


def notes(path):
    """What ninja knows: file -> the files that were read to make it."""
    data = path.read_bytes()
    at = data.index(b"\n") + 5  # A line and the version
    paths, reads = [], {}
    while at < len(data):
        size, = struct.unpack_from("<I", data, at)
        at += 4
        record = data[at:at + (size & 0x7fffffff)]
        at += len(record)
        if size >> 31:
            output, _, _, *inputs = struct.unpack(f"<{len(record) // 4}i", record)
            reads[output] = inputs  # The last note counts
        else:
            paths.append(record[:-4].rstrip(b"\0").decode())
    return paths, reads


def main(output):
    found = android_licenses.parts(output)
    named = {project for part in found for project in part.projects}
    modules = {part.name for part in found}
    known = build_android.projects()

    @functools.lru_cache(None)
    def project(path):
        """The project of a file, if no description names it or a part of it."""
        folders = path.split("/")
        for count in range(len(folders) - 1, 0, -1):
            if (place := "/".join(folders[:count])) in known:
                if place.startswith("prebuilts/") or f"{place}/".startswith(SAME):
                    return None
                return None if any(f"{n}/".startswith(f"{place}/") for n in named) else place
        return None

    paths, reads = notes(output.parents[2] / ".ninja_deps")
    unnamed = {}
    for made, inputs in reads.items():
        module = re.search(r"\.intermediates/.+/([^/]+)/android_[^/]*(?:x86_64|common)", paths[made])
        if module and module[1] in modules:
            for file in inputs:
                if place := project(paths[file]):
                    unnamed.setdefault(place, set()).add(module[1])
    for place, users in sorted(unnamed.items()):
        print(f"{place}: read for {', '.join(sorted(users)[:4])}")
    return bool(unnamed)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.exit(main(Path(sys.argv[1]).resolve()))
