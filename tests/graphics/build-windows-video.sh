#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-windows-video.sh OUTPUT.exe [MODEL.exe]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/kernel32.def" <<'DEF'
LIBRARY kernel32.dll
EXPORTS
ExitProcess
GetStdHandle
WriteFile
LoadLibraryA
GetModuleHandleA
GetProcAddress
DEF
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$here/windows_video_decode.c" -o "$tmp/video.obj"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /dynamicbase \
    /out:"${1:?output exe}" "$tmp/video.obj" "$tmp/kernel32.lib"
if [[ -n ${2:-} ]]; then
    clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror \
        -c "$here/windows_video_output_model.c" -o "$tmp/model.obj"
    lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /dynamicbase \
        /out:"$2" "$tmp/model.obj" "$tmp/kernel32.lib"
fi
