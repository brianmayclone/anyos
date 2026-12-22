#!/bin/sh
# SPDX-License-Identifier: MIT
# Usage: build-pe-dinput32.sh OUT.exe. Run it with windows_dinput32.py.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 OutputDebugStringA@4 CreateEventA@16 \
    WaitForSingleObject@8 Sleep@4 GetTickCount@0 GetModuleHandleA@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassA@4 CreateWindowExA@48 ShowWindow@8 SetForegroundWindow@4 \
    DefWindowProcA@16 PeekMessageA@20 DispatchMessageA@4 >"$work/user32.def"
printf '%s\n' 'LIBRARY dinput8.dll' EXPORTS DirectInput8Create@20 >"$work/dinput8.def"
for dll in kernel32 user32 dinput8; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_dinput32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
