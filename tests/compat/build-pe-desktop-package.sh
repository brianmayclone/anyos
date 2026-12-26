#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetPackageFamilyName GetPackageFullName GetApplicationUserModelId OpenProcess GetCurrentProcessId CloseHandle GetCurrentPackageId GetCurrentPackageFamilyName GetCurrentPackageFullName GetCurrentApplicationUserModelId GetCurrentPackagePath GetPackagePathByFullName GetFileAttributesW GetCommandLineW ExitProcess >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegCreateKeyExW RegSetValueExW RegDeleteKeyW RegCloseKey >"$work/advapi32.def"
llvm-dlltool -m i386:x86-64 -d "$work/advapi32.def" -l "$work/advapi32.lib"
printf '%s\n' 'LIBRARY combase.dll' EXPORTS RoInitialize RoUninitialize RoGetActivationFactory WindowsCreateString WindowsDeleteString WindowsGetStringRawBuffer >"$work/combase.def"
llvm-dlltool -m i386:x86-64 -d "$work/combase.def" -l "$work/combase.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_desktop_package.c" -o "$work/desktop_package.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/desktop_package.obj" "$work/kernel32.lib" "$work/advapi32.lib" "$work/combase.lib"
# A second path receives the manifest. Install both files, the manifest as
# AppxManifest.xml, in C:\Program Files\WindowsApps\FULL with FULL =
# Example.App_1.2.3.4_x64__s2ne61n4j7kre. The program exits 42 there until
# "register FULL" has run, then 0, and 17 at the next start after reading the
# persisted value. A copy elsewhere and a manifest with another version keep 42.
if [[ $# == 2 ]]; then
    cat >"$2" <<XML
<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
  <Identity Name="Example.App" Version="1.2.3.4" ProcessorArchitecture="x64" Publisher="CN=Example"/>
  <Applications>
    <Application Id="Demo" EntryPoint="Windows.FullTrustApplication" Executable="$(basename "$1")"/>
  </Applications>
</Package>
XML
fi
