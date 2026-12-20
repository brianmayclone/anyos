#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetCurrentPackageId GetCurrentPackageFamilyName GetCurrentPackageFullName GetCurrentApplicationUserModelId GetFileAttributesW ExitProcess >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
printf '%s\n' 'LIBRARY combase.dll' EXPORTS RoInitialize RoUninitialize RoGetActivationFactory WindowsCreateString WindowsDeleteString WindowsGetStringRawBuffer >"$work/combase.def"
llvm-dlltool -m i386:x86-64 -d "$work/combase.def" -l "$work/combase.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_desktop_package.c" -o "$work/desktop_package.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/desktop_package.obj" "$work/kernel32.lib" "$work/combase.lib"
# Supply a second output path to create a private synthetic catalog fixture
# beside the executable and AppxManifest.xml. Build WXE with WXE_MSIX_CATALOG
# set to this catalog's absolute path. Install both files at the first two
# paths it lists. The first launch exits 0. A second launch in the same guest
# exits 17 after reading the persisted value. A copy elsewhere or an extra
# byte appended to either file must produce the unpackaged result (42).
if [[ $# == 2 ]]; then
    PYTHONPATH="$(dirname "$0")" python3 -B - "$1" "$2" <<'PY'
from pathlib import Path
import sys
import msix

exe, catalog = map(Path, sys.argv[1:])
manifest = exe.parent / "AppxManifest.xml"
with manifest.open("x", encoding="utf-8") as out:
    out.write(f"""<Package xmlns="{msix.MANIFEST[1:-1]}">
      <Identity Name="Example.App" Version="1.2.3.4" ProcessorArchitecture="x64"
                Publisher="CN=Example"/>
      <Applications>
        <Application Id="Demo" EntryPoint="Windows.FullTrustApplication" Executable="{exe.name}"/>
      </Applications>
    </Package>""")
with catalog.open("x", encoding="utf-8") as out:
    out.write(msix.receipt(exe.parent, "Demo", exe.name))
PY
fi
