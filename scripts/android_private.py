"""Remove build-machine paths from the staged Android tree, before dex2oat."""
import os
from pathlib import Path
import re
import tempfile
from zipfile import ZipFile

import check_private

PACKAGES = {".apk", ".jar", ".apex", ".capex"}
PROPERTIES = {b"ro.build.user": b"anyos", b"ro.build.host": b"build"}


def clean(tree, source, output):
    """Only alter private staging copies. Never rewrite a signed archive."""
    roots = {source, output.parents[2]}
    words = check_private.private_words().copy()
    # The packer need not run on the machine that compiled Android.
    for root in roots:
        if root.is_absolute() and root != Path("/") and str(root) not in ("/mnt/axe/out", "/mnt/axe/src"):
            words[f"build path {len(words)}"] = str(root)
    if home := words.get("home folder"):
        roots.add(Path(home))
    prefixes = sorted((os.fsencode(p) + b"/" for p in roots if p.is_absolute() and p != Path("/")),
                      key=len, reverse=True)
    for path in tree.rglob("*"):
        if path.is_symlink() or not path.is_file() or path.suffix.lower() in PACKAGES:
            continue
        data = path.read_bytes()
        if data.startswith(b"PK") or (path.name != "build.prop" and not any(p in data for p in prefixes)):
            continue
        if b"\0" in data or data.startswith(b"\x7fELF"):
            # Preserve offsets, including references into the middle of a string.
            result = data
            for prefix in prefixes:
                neutral = b"/build"[:len(prefix)-1].ljust(len(prefix)-1, b"_") + b"/"
                result = result.replace(prefix, neutral)
        else:
            if path.name == "build.prop":
                for line in data.splitlines():
                    key, _, value = line.partition(b"=")
                    if key in PROPERTIES and value and value != PROPERTIES[key]:
                        word = value.decode()
                        if len(word) >= 4 and word.lower() not in check_private.COMMON and word not in words.values():
                            words[f"{key.decode()} {len(words)}"] = word
            result = text(data, prefixes, path.name == "build.prop")
        if result != data:
            with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as tmp:
                tmp.write(result)
            os.chmod(tmp.name, path.stat().st_mode & 0o777)
            os.replace(tmp.name, path)
    return words


def text(data, prefixes, properties):
    def comment(match):
        return b"" if any(p in match[0] for p in prefixes) else match[0]

    data = re.sub(rb"<!--.*?-->", comment, data, flags=re.S)
    lines = []
    for line in data.splitlines(keepends=True):
        if line.lstrip().startswith(b"#") and any(p in line for p in prefixes):
            continue
        key, sep, _ = line.partition(b"=")
        if properties and sep and key in PROPERTIES:
            line = key + b"=" + PROPERTIES[key] + b"\n"
        lines.append(line)
    return b"".join(lines)


def check(folder, words=None):
    """Include new boot images, license files and compressed package members."""
    if words is None:
        words = check_private.private_words().copy()
    if not words:
        raise RuntimeError("No build identifiers to check")
    wanted = check_private.patterns(words)
    for path in folder.rglob("*"):
        # Only the path inside the part is published. Include empty directories.
        relative = os.fsencode(path.relative_to(folder))
        if any(pattern.search(relative) for _, pattern in wanted):
            raise RuntimeError("Android contains a private path name")
        if path.is_symlink() or path.suffix.lower() not in PACKAGES or not path.is_file():
            continue
        # The general checker skips unreadable archives. Here they must be readable.
        with ZipFile(path) as archive:
            if archive.testzip() is not None:
                raise RuntimeError(f"Damaged Android package: {path.relative_to(folder)}")
    count, found = check_private.check([folder], words)
    if found or not count:
        first = found[0][0].removeprefix(str(folder) + "/").split(": ")[0] if found else "empty tree"
        raise RuntimeError(f"Android contains private build information: {len(found)} matches, first in {first}")
