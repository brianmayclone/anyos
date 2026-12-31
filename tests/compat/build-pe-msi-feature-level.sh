#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-msi-feature-level.sh OUT32 OUT64 PACKAGE
# The package belongs at C:\level.msi.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
msi='MsiSetInternalUI@8 MsiOpenPackageW@8 MsiDoActionW@8 MsiGetPropertyW@16 MsiSetPropertyW@12 MsiCloseHandle@4'
build() { # target, machine, output
    for dll in kernel32 msi; do
        [[ $dll == msi ]] && list=$msi || list=ExitProcess@4
        [[ $2 == i386 ]] || list=$(sed 's/@[0-9]*//g' <<<"$list")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$here/windows_msi_feature_level.c" -o "$work/test.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" \
        "$work/test.obj" "$work/kernel32.lib" "$work/msi.lib"
}
build i686 i386 "$1"
build x86_64 i386:x86-64 "$2"
python3 - "$here" "$3" <<'PY'
import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from msi_database import database
features = [("Main", 1, 512), ("Comes", 200, 1024), ("Leaves", 1, 2048)]
Path(sys.argv[2]).write_bytes(database([
    ("Property", ["Property:s72*", "Value:s0"], [
        ("ProductCode", "{6B7C8D9E-1122-4334-9556-778899AABBCC}"), ("ProductName", "Level"),
        ("ProductVersion", "1.0.0"), ("ProductLanguage", "1033"), ("Manufacturer", "anyOS")]),
    ("Directory", ["Directory:s72*", "Directory_Parent:s72?", "DefaultDir:s255"], [("TARGETDIR", "", "SourceDir")]),
    ("Component", ["Component:s72*", "ComponentId:s38?", "Directory_:s72", "Attributes:i2", "Condition:s255?",
                   "KeyPath:s72?"], [("In" + n, "", "TARGETDIR", 0, "", "") for n, _, _ in features]),
    ("Feature", ["Feature:s38*", "Feature_Parent:s38?", "Title:s64?", "Description:s255?", "Display:i2?",
                 "Level:i2", "Directory_:s72?", "Attributes:i2"],
     [(n, "", "", "", None, level, "", 0) for n, level, _ in features]),
    ("FeatureComponents", ["Feature_:s38*", "Component_:s72*"], [(n, "In" + n) for n, _, _ in features]),
    ("File", ["File:s72*", "Component_:s72", "FileName:s255", "FileSize:i4", "Version:s72?", "Language:s20?",
              "Attributes:i2?", "Sequence:i2"],
     [(n, "In" + n, n, size, "", "", None, i + 1) for i, (n, _, size) in enumerate(features)]),
    ("Condition", ["Feature_:s38*", "Level:i2*", "Condition:s255?"], [
        ("Comes", 1, 'WANTED="1" OR WANTED="3"'), ("Comes", 5, 'WANTED="2" OR WANTED="3"'),
        ("Leaves", 0, 'WANTED="1"'), ("Main", 1, 'WANTED="4"'), ("Main", 2, 'WANTED="4"'),
        ("Leaves", 2, 'WANTED="5"'), ("Leaves", 1, 'WANTED="5"')]),
]))
PY
