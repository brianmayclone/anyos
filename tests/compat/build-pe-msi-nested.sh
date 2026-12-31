#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-msi-nested.sh OUT32 PACKAGE32 [OUT64 PACKAGE64]
# The package belongs at C:\Users\Public\nested.msi.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 CloseHandle@4'
    [msi]='MsiDoActionW@8 MsiSetPropertyW@12 MsiGetPropertyW@16 MsiOpenPackageW@8 MsiCloseHandle@4')
build() { # target, machine, program, package
    local libraries=() entry=
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        [[ $2 == i386 ]] || list=$(sed 's/@[0-9]*//g' <<<"$list")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
        libraries+=("$work/$dll.lib")
    done
    flags=(--target="$1-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror)
    clang "${flags[@]}" -c "$here/windows_msi_nested.c" -o "$work/test.obj"
    clang "${flags[@]}" -DDLL -c "$here/windows_msi_nested.c" -o "$work/dll.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/test.obj" "${libraries[@]}"
    exports=(/export:Outer /export:Inner)
    [[ $2 == i386 ]] && exports=(/export:Outer=_Outer@4 /export:Inner=_Inner@4)
    lld-link /nodefaultlib /safeseh:no /dll "${exports[@]}" "/out:$work/probe.dll" "$work/dll.obj" "${libraries[@]}"
    python3 - "$here" "$4" "$work/probe.dll" <<'PY'
import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from msi_database import database
name = "{8E9FA0B1-1122-4334-9556-778899AABBCC}"
Path(sys.argv[2]).write_bytes(database([
    ("Property", ["Property:s72*", "Value:s0"], [
        ("ProductCode", name), ("ProductName", "Nested"), ("ProductVersion", "1.0.0"),
        ("ProductLanguage", "1033"), ("Manufacturer", "anyOS")]),
    ("Directory", ["Directory:s72*", "Directory_Parent:s72?", "DefaultDir:s255"], [("TARGETDIR", "", "SourceDir")]),
    ("Component", ["Component:s72*", "ComponentId:s38?", "Directory_:s72", "Attributes:i2", "Condition:s255?",
                   "KeyPath:s72?"], [("Main", name, "TARGETDIR", 0, "", "")]),
    ("Feature", ["Feature:s38*", "Feature_Parent:s38?", "Title:s64?", "Description:s255?", "Display:i2?",
                 "Level:i2", "Directory_:s72?", "Attributes:i2"], [("All", "", "", "", None, 1, "", 0)]),
    ("FeatureComponents", ["Feature_:s38*", "Component_:s72*"], [("All", "Main")]),
    ("Binary", ["Name:s72*", "Data:v0"], [("Dll", None)]),
    ("CustomAction", ["Action:s72*", "Type:i2", "Source:s72?", "Target:s255?"], [
        ("Inner", 1, "Dll", "Inner"), ("Outer", 1, "Dll", "Outer"), ("SetStage", 51, "Stage", "1")]),
], [("Binary.Dll", Path(sys.argv[3]).read_bytes())]))
PY
}
build i686 i386 "$1" "$2"
[[ $# -lt 4 ]] || build x86_64 i386:x86-64 "$3" "$4"
