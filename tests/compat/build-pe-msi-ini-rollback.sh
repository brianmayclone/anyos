#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-msi-ini-rollback.sh OUT32 PACKAGE
# The package belongs at C:\inirb.msi.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetFileAttributesW@4 GetPrivateProfileStringW@24 \
    CreateDirectoryW@8 DeleteFileW@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY msi.dll' EXPORTS MsiConfigureProductExW@16 MsiInstallProductW@8 MsiSetInternalUI@8 >"$work/msi.def"
for dll in kernel32 msi; do llvm-dlltool -k -m i386 -d "$work/$dll.def" -l "$work/$dll.lib"; done
flags=(--target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror)
clang "${flags[@]}" -c "$here/windows_msi_ini_rollback.c" -o "$work/test.obj"
clang "${flags[@]}" -DDLL -c "$here/windows_msi_ini_rollback.c" -o "$work/fail.obj"
lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$1" "$work"/{test.obj,kernel32.lib,msi.lib}
lld-link /nodefaultlib /safeseh:no /dll /export:Fail=_Fail@4 "/out:$work/fail.dll" "$work/fail.obj"
python3 - "$here" "$2" "$work/fail.dll" <<'PY'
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


text = b"[base]\r\nx=1\r\n"
steps = {"CostInitialize": 800, "FileCost": 900, "CostFinalize": 1000, "InstallValidate": 1400, "InstallInitialize": 1500,
         "ProcessComponents": 1600, "RemoveIniValues": 3100, "RemoveFiles": 3500, "InstallFiles": 4000, "WriteIniValues": 5100,
         "RegisterProduct": 6100, "PublishFeatures": 6300, "PublishProduct": 6400, "InstallFinalize": 6600}
Path(sys.argv[2]).write_bytes(database([
    ("Property", ["Property:s72*", "Value:s0"], [
        ("ProductCode", "{7C8D9EAF-1122-4334-9556-778899AABBCC}"), ("ProductName", "IniRollback"),
        ("ProductVersion", "1.0.0"), ("ProductLanguage", "1033"), ("Manufacturer", "anyOS")]),
    ("Directory", ["Directory:s72*", "Directory_Parent:s72?", "DefaultDir:s255"],
     [("TARGETDIR", "", "SourceDir"), ("INIDIR", "TARGETDIR", "inirb")]),
    ("Component", ["Component:s72*", "ComponentId:s38?", "Directory_:s72", "Attributes:i2", "Condition:s255?",
                   "KeyPath:s72?"], [("Ini", "{8D9EAFB0-1122-4334-9556-778899AABBCC}", "INIDIR", 0, "", "File")]),
    ("Feature", ["Feature:s38*", "Feature_Parent:s38?", "Title:s64?", "Description:s255?", "Display:i2?",
                 "Level:i2", "Directory_:s72?", "Attributes:i2"], [("Main", "", "", "", None, 1, "", 0)]),
    ("FeatureComponents", ["Feature_:s38*", "Component_:s72*"], [("Main", "Ini")]),
    ("File", ["File:s72*", "Component_:s72", "FileName:s255", "FileSize:i4", "Version:s72?", "Language:s20?",
              "Attributes:i2?", "Sequence:i2"], [("File", "Ini", "a.ini", len(text), "", "", None, 1)]),
    ("Media", ["DiskId:i2*", "LastSequence:i2", "DiskPrompt:s64?", "Cabinet:s255?", "VolumeLabel:s32?", "Source:s72?"],
     [(1, 1, "", "#files.cab", "", "")]),
    ("IniFile", ["IniFile:s72*", "FileName:s255", "DirProperty:s72?", "Section:s96", "Key:s128", "Value:s255",
                 "Action:i2", "Component_:s72"], [("Change", "a.ini", "INIDIR", "made", "by", "2", 0, "Ini")]),
    ("Binary", ["Name:s72*", "Data:v0"], [("Dll", None)]),
    ("CustomAction", ["Action:s72*", "Type:i2", "Source:s72?", "Target:s255?"], [("Fails", 1025, "Dll", "Fail")]),
    ("InstallExecuteSequence", ["Action:s72*", "Condition:s255?", "Sequence:i2?"],
     [*((name, "", at) for name, at in steps.items()), ("Fails", "FAIL", 6500)]),
], [("files.cab", cabinet("File", text)), ("Binary.Dll", Path(sys.argv[3]).read_bytes())]))
PY
