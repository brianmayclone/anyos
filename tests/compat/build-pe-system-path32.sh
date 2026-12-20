#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryW@4 LoadLibraryA@4 LoadLibraryExW@12 GetModuleHandleW@4 GetLastError@0 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
printf '%s\n' 'LIBRARY shlwapi.dll' EXPORTS StrPBrkW@8 PathFindExtensionW@4 PathRemoveExtensionW@4 \
    PathFindFileNameW@4 PathStripPathW@4 PathRemoveFileSpecW@4 PathIsRootW@4 PathStripToRootW@4 \
    UrlUnescapeA@16 PathCommonPrefixW@12 PathCombineW@12 PathAppendW@8 PathCanonicalizeW@8 PathQuoteSpacesW@4 PathRemoveArgsW@4 \
    PathIsDirectoryW@4 PathFileExistsW@4 >"$work/shlwapi.def"
llvm-dlltool -m i386 -k -d "$work/shlwapi.def" -l "$work/shlwapi.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_system_path32.c" -o "$work/system_path.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/system_path.obj" "$work/kernel32.lib" "$work/shlwapi.lib"
