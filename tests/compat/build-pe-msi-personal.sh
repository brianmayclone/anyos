#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-msi-personal.sh OUT32 OUT64 PACKAGE
# The package belongs at C:\Users\Public\own.msi. Start the programs with an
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
python3 - "$here" "$3" <<'PY'
import struct
import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from msi_database import database


def cabinet(name, data):
    """One stored file"""
    entry = struct.pack("<IIHHHH", len(data), 0, 0, 0x5C21, 0, 0x20) + name.encode() + b"\0"
    at = 36 + 8 + len(entry)
    head = struct.pack("<4sIIIIIBBHHHHH", b"MSCF", 0, at + 8 + len(data), 0, 44, 0, 3, 1, 1, 1, 0, 0, 0)
    return head + struct.pack("<IHH", at, 1, 0) + entry + struct.pack("<IHH", 0, len(data), len(data)) + data


text = b"for one user\r\n"
steps = {"CostInitialize": 800, "FileCost": 900, "CostFinalize": 1000, "InstallValidate": 1400, "InstallInitialize": 1500,
         "ProcessComponents": 1600, "RemoveRegistryValues": 2600, "RemoveShortcuts": 3200, "RemoveFiles": 3500,
         "InstallFiles": 4000, "CreateShortcuts": 4500, "WriteRegistryValues": 5000, "RegisterProduct": 6100,
         "PublishFeatures": 6300, "PublishProduct": 6400, "InstallFinalize": 6600}
Path(sys.argv[2]).write_bytes(database([
    ("Property", ["Property:s72*", "Value:s0"], [
        ("ProductCode", "{9EAFB0C1-1122-4334-9556-778899AABBCC}"), ("ProductName", "Own"),
        ("ProductVersion", "1.0.0"), ("ProductLanguage", "1033"), ("Manufacturer", "anyOS")]),
    ("Directory", ["Directory:s72*", "Directory_Parent:s72?", "DefaultDir:s255"],
     [("TARGETDIR", "", "SourceDir"), ("LocalAppDataFolder", "TARGETDIR", "."), ("OWNDIR", "LocalAppDataFolder", "AnyOwn"),
      ("ProgramMenuFolder", "TARGETDIR", ".")]),
    ("Component", ["Component:s72*", "ComponentId:s38?", "Directory_:s72", "Attributes:i2", "Condition:s255?",
                   "KeyPath:s72?"], [("Own", "{AFB0C1D2-1122-4334-9556-778899AABBCC}", "OWNDIR", 0, "", "File")]),
    ("Feature", ["Feature:s38*", "Feature_Parent:s38?", "Title:s64?", "Description:s255?", "Display:i2?",
                 "Level:i2", "Directory_:s72?", "Attributes:i2"], [("Main", "", "", "", None, 1, "", 0)]),
    ("FeatureComponents", ["Feature_:s38*", "Component_:s72*"], [("Main", "Own")]),
    ("File", ["File:s72*", "Component_:s72", "FileName:s255", "FileSize:i4", "Version:s72?", "Language:s20?",
              "Attributes:i2?", "Sequence:i2"], [("File", "Own", "own.txt", len(text), "", "", None, 1)]),
    ("Media", ["DiskId:i2*", "LastSequence:i2", "DiskPrompt:s64?", "Cabinet:s255?", "VolumeLabel:s32?", "Source:s72?"],
     [(1, 1, "", "#files.cab", "", "")]),
    ("Registry", ["Registry:s72*", "Root:i2", "Key:s255", "Name:s255?", "Value:s0?", "Component_:s72"],
     [("Folder", -1, "Software\\anyOS Own", "Folder", "[OWNDIR]", "Own")]),
    ("Shortcut", ["Shortcut:s72*", "Directory_:s72", "Name:s128", "Component_:s72", "Target:s72", "Arguments:s255?",
                  "Description:s255?", "Hotkey:i2?", "Icon_:s72?", "IconIndex:i2?", "ShowCmd:i2?", "WkDir:s72?"],
     [("Menu", "ProgramMenuFolder", "Any Own", "Own", "[#File]", "", "", None, "", None, None, "OWNDIR")]),
    ("InstallExecuteSequence", ["Action:s72*", "Condition:s255?", "Sequence:i2?"],
     [(name, "", at) for name, at in steps.items()]),
], [("files.cab", cabinet("File", text))]))
PY
