#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-msi-personal.sh OUT32 OUT64 PACKAGE SEARCHING
# The packages belong at C:\Users\Public\own.msi and seek.msi. Start the programs with an
# account that has no administrator rights.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetFileAttributesW@4 ExpandEnvironmentStringsW@12 GetCommandLineW@0'
    [advapi32]='RegGetValueW@28'
    [msi]='MsiInstallProductW@8 MsiConfigureProductExW@16 MsiQueryProductStateW@4 MsiGetProductInfoExW@24 MsiGetProductInfoW@16 MsiSetInternalUI@8')
build() { # target, machine, output
    libraries=()
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        [[ $2 == i386 ]] || list=$(sed 's/@[0-9]*//g' <<<"$list")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
        libraries+=("$work/$dll.lib")
    done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$here/windows_msi_personal.c" -o "$work/test.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/test.obj" "${libraries[@]}"
}
build i686 i386 "$1"
build x86_64 i386:x86-64 "$2"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -Wall -Wextra -Werror -DDLL -c "$here/windows_msi_personal.c" -o "$work/fail.obj"
lld-link /nodefaultlib /safeseh:no /dll /export:Fail=_Fail@4 "/out:$work/fail.dll" "$work/fail.obj"
python3 - "$here" "$3" "$4" "$work/fail.dll" <<'PY'
import struct
import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from msi_database import database


def cabinet(files):
    """Stored files"""
    entries, data = b"", b""
    for name, text in files:
        entries += struct.pack("<IIHHHH", len(text), len(data), 0, 0x5C21, 0, 0x20) + name.encode() + b"\0"
        data += text
    at = 36 + 8 + len(entries)
    head = struct.pack("<4sIIIIIBBHHHHH", b"MSCF", 0, at + 8 + len(data), 0, 44, 0, 3, 1, 1, len(files), 0, 0, 0)
    return head + struct.pack("<IHH", at, 1, 0) + entries + struct.pack("<IHH", 0, len(data), len(data)) + data


STEPS = {"AppSearch": 400, "CostInitialize": 800, "FileCost": 900, "CostFinalize": 1000, "InstallValidate": 1400,
         "InstallInitialize": 1500, "ProcessComponents": 1600, "RemoveRegistryValues": 2600, "RemoveShortcuts": 3200,
         "RemoveFiles": 3500, "InstallFiles": 4000, "CreateShortcuts": 4500, "WriteRegistryValues": 5000,
         "RegisterProduct": 6100, "PublishFeatures": 6300, "PublishProduct": 6400, "InstallFinalize": 6600}


def package(path, number, name, folders, parts, rows, more=(), streams=(), late=()):
    """`parts` are (component, identifier, folder, key file, name, text)"""
    Path(path).write_bytes(database([
        ("Property", ["Property:s72*", "Value:s0"], [
            ("ProductCode", "{%s-1122-4334-9556-778899AABBCC}" % number), ("ProductName", name),
            ("ProductVersion", "1.0.0"), ("ProductLanguage", "1033"), ("Manufacturer", "anyOS")]),
        ("Directory", ["Directory:s72*", "Directory_Parent:s72?", "DefaultDir:s255"],
         [("TARGETDIR", "", "SourceDir"), *folders]),
        ("Component", ["Component:s72*", "ComponentId:s38?", "Directory_:s72", "Attributes:i2", "Condition:s255?",
                       "KeyPath:s72?"],
         [(c, "{%s-1122-4334-9556-778899AABBCC}" % i, d, 0, "", f) for c, i, d, f, _, _ in parts]),
        ("Feature", ["Feature:s38*", "Feature_Parent:s38?", "Title:s64?", "Description:s255?", "Display:i2?",
                     "Level:i2", "Directory_:s72?", "Attributes:i2"], [("Main", "", "", "", None, 1, "", 0)]),
        ("FeatureComponents", ["Feature_:s38*", "Component_:s72*"], [("Main", p[0]) for p in parts]),
        ("File", ["File:s72*", "Component_:s72", "FileName:s255", "FileSize:i4", "Version:s72?", "Language:s20?",
                  "Attributes:i2?", "Sequence:i2"],
         [(p[3], p[0], p[4], len(p[5]), "", "", None, at + 1) for at, p in enumerate(parts)]),
        ("Media", ["DiskId:i2*", "LastSequence:i2", "DiskPrompt:s64?", "Cabinet:s255?", "VolumeLabel:s32?",
                   "Source:s72?"], [(1, len(parts), "", "#files.cab", "", "")]),
        ("Registry", ["Registry:s72*", "Root:i2", "Key:s255", "Name:s255?", "Value:s0?", "Component_:s72"], rows),
        *more,
        ("InstallExecuteSequence", ["Action:s72*", "Condition:s255?", "Sequence:i2?"],
         [*((name, "", at) for name, at in STEPS.items()), *late]),
    ], [("files.cab", cabinet([(p[3], p[5]) for p in parts])), *streams]))


shortcut = ["Shortcut:s72*", "Directory_:s72", "Name:s128", "Component_:s72", "Target:s72", "Arguments:s255?",
            "Description:s255?", "Hotkey:i2?", "Icon_:s72?", "IconIndex:i2?", "ShowCmd:i2?", "WkDir:s72?"]
profile, menu = ("LocalAppDataFolder", "TARGETDIR", "."), ("ProgramMenuFolder", "TARGETDIR", ".")
package(sys.argv[2], "9EAFB0C1", "Own", [profile, ("OWNDIR", "LocalAppDataFolder", "AnyOwn"), menu], [
    ("Own", "AFB0C1D2", "OWNDIR", "File", "own.txt", b"for one user\r\n"),
    ("Menu", "C1D2E3F4", "ProgramMenuFolder", "Note", "own-note.txt", b"in the menu\r\n"),
], [("Folder", -1, "Software\\anyOS Own", "Folder", "[OWNDIR]", "Own")], [
    ("Shortcut", shortcut, [("Link", "ProgramMenuFolder", "Any Own", "Own", "[#File]", "", "", None, "", None, None,
                             "OWNDIR")]),
    ("Binary", ["Name:s72*", "Data:v0"], [("Dll", None)]),
    ("CustomAction", ["Action:s72*", "Type:i2", "Source:s72?", "Target:s255?"], [("Fails", 1025, "Dll", "Fail")]),
], [("Binary.Dll", Path(sys.argv[4]).read_bytes())], [("Fails", "FAIL", 6500)])
package(sys.argv[3], "B0C1D2E3", "Seek", [profile, ("SEEKDIR", "LocalAppDataFolder", "AnySeek")], [
    ("Seek", "D2E3F4A5", "SEEKDIR", "File", "seek.txt", b"found\r\n"),
], [("Found", -1, "Software\\anyOS Seek", "Found", "[FOUND]", "Seek")], [
    ("AppSearch", ["Property:s72*", "Signature_:s72*"], [("FOUND", "Note")]),
    ("CompLocator", ["Signature_:s72*", "ComponentId:s38", "Type:i2?"],
     [("Note", "{C1D2E3F4-1122-4334-9556-778899AABBCC}", 1)]),
])
PY
