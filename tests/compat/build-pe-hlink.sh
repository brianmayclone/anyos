#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-hlink.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # dll names...
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetTempPathW GetFileAttributesW DeleteFileW
library ole32 CoTaskMemFree CoInitializeEx CoCreateInstance OleSaveToStream OleLoadFromStream CreateStreamOnHGlobal
library hlink 'HlinkCreateFromMoniker @3 NONAME' \
    'HlinkCreateFromString @4 NONAME' \
    'HlinkCreateBrowseContext @6 NONAME' \
    'HlinkClone @7 NONAME' \
    'HlinkNavigateToStringReference @8 NONAME' \
    'HlinkOnNavigate @9 NONAME' \
    'HlinkNavigate @10 NONAME' \
    'HlinkParseDisplayName @18 NONAME' \
    'HlinkIsShortcut @25 NONAME' \
    'HlinkResolveShortcutToString @26 NONAME' \
    'HlinkCreateShortcutFromString @27 NONAME' \
    'HlinkGetValueFromParams @28 NONAME' \
    'HlinkTranslateURL @31 NONAME' \
    'HlinkCreateExtensionServices @32 NONAME'
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_hlink.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$1" \
    "$work/test.obj" "$work"/*.lib
