#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-msi-missing-entry.sh OUT32 OUT64 PACKAGE
# The package belongs at C:\entry.msi.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names='ExitProcess@4'
msi='MsiSetInternalUI@8 MsiOpenPackageW@8 MsiDoActionW@8 MsiGetPropertyW@16 MsiSetPropertyW@12 MsiCloseHandle@4'
build() { # target, machine, output, options
    for dll in kernel32 msi; do
        [[ $dll == msi ]] && list=$msi || list=$names
        [[ $2 == i386 ]] || list=$(sed 's/@[0-9]*//g' <<<"$list")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror ${4:-} \
        -c "$here/windows_msi_missing_entry.c" -o "$work/test.obj"
    if [[ ${4:-} ]]; then set -- "$1" "$2" "$3" /dll $([[ $2 == i386 ]] && echo /export:Present=_Present@4)
    else set -- "$1" "$2" "$3" /entry:mainCRTStartup /subsystem:console; fi
    lld-link /nodefaultlib /safeseh:no "/out:$3" "${@:4}" "$work/test.obj" "$work/kernel32.lib" "$work/msi.lib"
}
build i686 i386 "$1"
build x86_64 i386:x86-64 "$2"
build i686 i386 "$work/probe32.dll" -DDLL
build x86_64 i386:x86-64 "$work/probe64.dll" -DDLL
python3 - "$here" "$work" "$3" <<'PY'
import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from msi_database import database
kinds = [("Fails", 1, "Present"), ("FailsAndGoesOn", 65, "Present"), ("Missing", 1, "Absent"), ("Marked", 1 + 64 + 2048 + 8192, "Present"),
          ("MissingAndGoesOn", 65, "Absent")]
actions = [(n + w, t, "Probe" + w, e) for w in ("32", "64") for n, t, e in kinds]
Path(sys.argv[3]).write_bytes(database([
    ("Property", ["Property:s72*", "Value:s0"], [
        ("ProductCode", "{5A6B7C8D-1122-4334-9556-778899AABBCC}"), ("ProductName", "Entry"),
        ("ProductVersion", "1.0.0"), ("ProductLanguage", "1033"), ("Manufacturer", "anyOS")]),
    ("Binary", ["Name:s72*", "Data:v0"], [("Probe32", None), ("Probe64", None)]),
    ("CustomAction", ["Action:s72*", "Type:i2", "Source:s72?", "Target:s255?"], actions),
], [("Binary.Probe" + w, Path(sys.argv[2], "probe" + w + ".dll").read_bytes()) for w in ("32", "64")]))
PY
