#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Run both programs in a disposable guest. Expect exit 0 from each.
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
printf '%s\n' ExitProcess@4 GetLastError@0 GetTempPathA@8 CreateFileA@28 WriteFile@20 ReadFile@20 \
    CloseHandle@4 DeleteFileA@4 CreateDirectoryA@8 RemoveDirectoryA@4 GetFileAttributesA@4 >kernel32
printf '%s\n' RegOpenKeyExA@20 RegQueryValueExA@24 RegCloseKey@4 >advapi32
printf '%s\n' SetupOpenInfFileA@16 SetupCloseInfFile@4 SetupFindFirstLineA@16 SetupFindNextLine@8 \
    SetupGetLineTextA@28 SetupInstallFromInfSectionA@44 SetupDefaultQueueCallbackA@16 \
    SetupDiGetClassDevsA@16 SetupDiClassGuidsFromNameA@16 SetupDiClassGuidsFromNameW@16 >setupapi
for width in 32 64; do
    machine=i386 target=i686 link=x86 names=(cat)
    [ $width = 32 ] || machine=i386:x86-64 target=x86_64 link=x64 names=(sed 's/@.*//')
    for lib in kernel32 advapi32 setupapi; do
        { printf '%s\n' "LIBRARY $lib.dll" EXPORTS; "${names[@]}" <$lib; } >$lib.def
        llvm-dlltool -m $machine -k -d $lib.def -l $lib.lib
    done
    clang --target=$target-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$src/windows_setupapi.c" -o main.obj
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/setupapi$width.exe" main.obj kernel32.lib advapi32.lib setupapi.lib
done
