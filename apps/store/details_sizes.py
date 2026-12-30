"""Estimate each Store install separately against the same LXE base."""
from pathlib import Path
from typing import NamedTuple


# The LXE --setup commands in blender.rs, cli.rs, office.rs and vulkan.rs
# install these packages instead of simply asking for the catalog ID.
SETUP = {
    "blender": ("blender", "python3-numpy"),
    "gimp": ("gimp", "iso-codes", "libasound2"),
    "libreoffice": (
        "base-files", "libc-bin", "coreutils", "dash", "bash",
        "libreoffice-core", "libreoffice-writer", "libreoffice-calc",
        "libreoffice-impress", "libreoffice-style-colibre",
        "fonts-dejavu-core", "fonts-liberation", "fontconfig",
    ),
    "vulkan-tools": (
        "base-files", "libc-bin", "coreutils", "libvulkan1",
        "mesa-vulkan-drivers", "vulkan-tools",
    ),
}
FIELDS = {"Package", "Architecture", "Filename", "Version", "Size",
          "Installed-Size", "Depends", "Pre-Depends", "Provides"}
MAX_BYTES = (1 << 64) - 1


class Package(NamedTuple):
    version: str
    download: int | None
    installed: int | None
    groups: tuple


def _records(stream):
    fields = {}
    key = None
    for line in stream:
        if not line.strip():
            if fields:
                yield fields
            fields = {}
            key = None
        elif line.startswith((" ", "\t")):
            if key in fields:
                fields[key] += " " + line.strip()
        else:
            key, _, value = line.partition(":")
            if key in FIELDS:
                fields[key] = value.strip()
    if fields:
        yield fields


def _bytes(value, unit):
    if value.isascii() and value.isdecimal() and len(value) <= 20:
        size = int(value) * unit
        if size <= MAX_BYTES:
            return size
    return None


def _groups(value):
    # Like LXE, ignore version constraints and multiarch qualifiers.
    for group in value.split(","):
        names = []
        for item in group.split("|"):
            words = item.split()
            if words:
                name = words[0].partition(":")[0]
                if name and name not in names:
                    names.append(name)
        if names:
            yield tuple(names)


def _index(stream):
    packages, providers = {}, {}
    for fields in _records(stream):
        name = fields.get("Package")
        if not name or name in packages or not fields.get("Filename"):
            continue
        if fields.get("Architecture") not in ("all", "amd64"):
            continue
        packages[name] = Package(
            fields.get("Version", ""),
            _bytes(fields.get("Size", ""), 1),
            _bytes(fields.get("Installed-Size", ""), 1024),
            tuple(_groups(fields.get("Pre-Depends", "") + "," + fields.get("Depends", ""))),
        )
        for group in _groups(fields.get("Provides", "")):
            for alias in group:
                providers.setdefault(alias, name)
    return packages, providers


def _preferred(name):
    return "mawk" if name == "awk" else name


def _support(uses):
    # Second pass in liblxecore/src/package.rs, as defined in removal::support.
    if "libx11-6" in uses:
        yield from ("base-files", "libc-bin", "coreutils", "sed", "dash", "bash",
                    "fontconfig", "fonts-dejavu-core")
    gtk = uses & {"libgtk2.0-0", "libgtk-3-0", "libgtk-4-1"}
    qt = uses & {"libqt5gui5", "libqt6gui6"}
    if gtk or qt:
        yield "adwaita-icon-theme"
    if qt and uses & {"libqt5dbus5", "libqt6dbus6"}:
        yield "dbus-daemon"
    if gtk:
        yield from ("libgdk-pixbuf2.0-bin", "shared-mime-info", "librsvg2-common",
                    "libglib2.0-bin", "gsettings-desktop-schemas")
    if "libgtk2.0-0" in uses:
        yield "gtk2-engines-pixbuf"
    if uses & {"libgl1", "libglx0"}:
        yield from ("libgl1-mesa-dri", "libglx-mesa0")
    if "kdenlive" in uses:
        yield from ("mediainfo", "frei0r-plugins")


def _plan(roots, installed, packages, providers):
    # Mirror liblxecore/src/package.rs. Both pending and completed packages
    # satisfy dependencies, including cycles. Each contributes only once.
    chosen = set()

    def present(name):
        return name in installed or name in chosen

    def resolve(name, depth):
        if depth > 32:
            return False
        if present(name):
            return True
        name = _preferred(name)
        if name not in packages:
            name = providers.get(name)
        if name is None:
            return False
        if present(name):
            return True
        chosen.add(name)
        for group in packages[name].groups:
            if len(group) > 1 and any(present(_preferred(alt)) for alt in group):
                continue
            if not any(resolve(alt, depth + 1) for alt in group):
                chosen.remove(name)
                return False
        return True

    if not all(resolve(root, 0) for root in roots):
        return None
    if all(resolve(root, 0) for root in _support(installed | chosen)):
        return chosen
    return None


def sizes(stream, ids, installed):
    """Return version, download bytes and unpacked bytes for complete plans.

    The input is a text stream of Debian Packages paragraphs. Omit unknown
    totals instead of advertising a partial download or disk requirement.
    """
    packages, providers = _index(stream)
    companions = {}
    for row in Path(__file__).with_name("debian-companions.tsv").read_text(encoding="utf-8").splitlines():
        app, extra = row.split("\t")
        companions.setdefault(app, []).append(extra)
    result = {}
    for app in sorted(ids):
        if app not in packages or not packages[app].version:
            continue
        roots = SETUP.get(app, (app, *companions.get(app, ())))
        plan = _plan(roots, installed, packages, providers)
        if plan is None:
            continue
        download = unpacked = 0
        for name in plan:
            package = packages[name]
            if package.download is None or package.installed is None:
                break
            download += package.download
            unpacked += package.installed
        else:
            if max(download, unpacked) <= MAX_BYTES:
                result[app] = packages[app].version, download, unpacked
    return result
