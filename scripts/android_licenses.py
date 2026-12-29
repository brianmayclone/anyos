"""Licenses of the Android files of AXE, from what the Android build knows.

The build describes every part in a small file: its project, its license texts
and the parts that it needs. axe-licenses.tsv names the description of
each file that AXE takes, see scripts/android/device/build/tasks/axe.mk. This
follows them to everything that ended up in the files.
"""
from pathlib import Path
import re

FIELD = re.compile(r'^(\w+): "?([^"\n]*)"?$', re.M)
DEPENDENCY = re.compile(r'^deps: \{\n  file: "([^"]*)"\n((?:  annotations: "[^"]*"\n)*)\}', re.M)
# Whoever passes parts under these licenses on has to offer their source.
SOURCE = re.compile(r"\bL?GPL-|\bL?GPL$")
# Tools of the build and what AXE leaves out. None of it may get into a file.
NEVER = ("device/anyos/axe/clikt", "device/anyos/axe/trove", "external/aac", "external/dng_sdk", "prebuilts/gradle-plugin",
         "prebuilts/sdk", "prebuilts/tools")
# Put together from lists of the framework, without a description
MADE = {"system/etc/boot-image.bprof", "system/etc/boot-image.prof", "system/etc/event-log-tags"}

# Modules that are only tables, under the license of their project
TABLES = {"com.android.tzdata"}

# Parts that are compiled with header files of another project, which their description does not say.
# project of the part -> (that project, its license file, its licenses). scripts/android/headers.py finds them.
HEADERS = {
    "external/tensorflow": (("external/neon_2_sse", "LICENSE", "BSD"), ("external/double-conversion", "LICENSE", "BSD")),
    "system/extras/f2fs_utils": (("external/f2fs-tools", "NOTICE", "GPL-2.0"),),
    "system/extras/squashfs_utils": (("external/squashfs-tools", "NOTICE", "GPL-2.0"),),
}


class Part:
    def __init__(self, path):
        text = path.read_text()
        fields = {}
        for key, value in FIELD.findall(text):
            fields.setdefault(key, []).append(value)
        self.name = (fields.get("module_name") or ["?"])[0] or path.name.removesuffix(".meta_lic")
        self.projects = fields.get("projects", [])
        self.kinds = [kind.removeprefix("SPDX-license-identifier-") for kind in fields.get("license_kinds", [])]
        self.conditions = set(fields.get("license_conditions", []))
        self.texts = [text.split(":")[0].removeprefix("/mnt/axe/src/") for text in fields.get("license_texts", [])]
        for project, text, kind in [given for project in self.projects for given in HEADERS.get(project, ())]:
            self.projects.append(project)
            self.texts.append(f"{project}/{text}")
            self.kinds.append(kind)
        self.module = any(file.endswith("apex") for file in fields.get("installed", []))
        # Libraries that are only loaded count as well: the modules name theirs like this.
        self.needs = [file for file, notes in DEPENDENCY.findall(text) if "toolchain" not in notes]


def parts(output):
    """All parts inside the files that AXE takes."""
    def local(path):
        # New builds use the fixed mount in build.sh. Earlier ones already
        # contain absolute paths on the host.
        if path.startswith("/mnt/axe/out/"):
            return output.parents[2] / path.removeprefix("/mnt/axe/out/")
        return Path(path)

    missing, todo = [], []
    for line in (output / "axe-licenses.tsv").read_text().splitlines():
        file, description = line.split("\t")
        if description in ("", "0p"):
            name = file.split("/target/product/axe/")[-1]
            if name not in MADE and not local(file).is_symlink():  # A command of toybox, for example
                missing.append(name)
        else:
            todo.append(description)
    if missing:
        raise RuntimeError(f"Android names no license for {', '.join(missing[:9])}")
    found = {}
    while todo:
        path = local(todo.pop())
        if path not in found:
            found[path] = part = Part(path)
            if wrong := [project for project in part.projects if project.startswith(NEVER)]:
                raise RuntimeError(f"{part.name} of {wrong[0]} must not be part of the result")
            todo += part.needs
            if part.module and part.name not in TABLES:  # The contents of a module (APEX) are described where it was made
                inside = list((output.parents[2] / "soong/.intermediates" / part.projects[0] / part.name).glob("android_common*/*/meta_lic"))
                if not inside:
                    raise RuntimeError(f"Android does not describe the contents of {part.name}")
                todo += map(str, inside)
    return list(found.values())


def texts(source, found):
    """Every license text once, with the projects that it belongs to."""
    texts = {}
    for part in found:
        for file in part.texts:
            data = (source / file).read_bytes().strip()
            texts.setdefault(data, set()).update(part.projects or [str(Path(file).parent)])
    return sorted((sorted(projects), data) for data, projects in texts.items())


def to_offer(found, projects):
    """The projects among PROJECTS that have parts under the GPL or LGPL: path -> licenses."""
    offer = {}
    for part in found:
        kinds = {kind for kind in part.kinds if SOURCE.search(kind)}
        for place in part.projects if kinds else ():
            # Rust's library and the notes for the compiler R8 are under MIT, Apache and BSD, only
            # their license files name other programs too. The rest of prebuilts is not used.
            if not place.startswith("prebuilts/"):
                project = max((p for p in projects if f"{place}/".startswith(f"{p}/")), key=len)
                offer.setdefault(project, set()).update(kinds)
    return dict(sorted(offer.items()))
