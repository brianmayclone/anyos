#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the _Property probe: build-pe-msi-properties.sh OUT.exe [i386|x64]
set -eu
out=${1:?output executable}
arch=${2:-i386}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [ "$arch" = x64 ]; then
    target=x86_64 machine=i386:x86-64 link=x64
else
    target=i686 machine=i386 link=x86
fi
# PE32 imports carry the stdcall argument size.
def() {
    if [ "$arch" = x64 ]; then sed 's/@[0-9]* @/ @/; s/@[0-9]*$//'; else cat; fi
}
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 | def >"$work/kernel32.def"
def >"$work/msi.def" <<'DEF'
LIBRARY msi.dll
EXPORTS
MsiCloseHandle@4 @8 NONAME
MsiCreateRecord@4 @17 NONAME
MsiDatabaseOpenViewW@12 @32 NONAME
MsiGetActiveDatabase@4 @49 NONAME
MsiOpenDatabaseW@12 @92 NONAME
MsiOpenPackageW@8 @94 NONAME
MsiRecordGetFieldCount@4 @115 NONAME
MsiRecordGetStringW@16 @118 NONAME
MsiRecordSetStringW@12 @125 NONAME
MsiSetPropertyW@12 @145 NONAME
MsiViewExecute@8 @159 NONAME
MsiViewFetch@8 @160 NONAME
DEF
for dll in kernel32 msi; do
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=$target-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe \
    -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_msi_properties.c" -o "$work/msi.obj"
lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/msi.obj" "$work/kernel32.lib" "$work/msi.lib"
