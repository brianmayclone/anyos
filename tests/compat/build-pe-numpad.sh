#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [[ ${3:-} == locks || ${3:-} == scroll || ${3:-} == held || ${3:-} == ctrl ]]; then
    flags=()
    if [[ $3 == ctrl ]]; then flags=(-DTEST_CTRL); fi
    if [[ $3 == held ]]; then flags=(-DTEST_HELD); fi
    if [[ $3 == scroll ]]; then flags=(-DTEST_SCROLL); fi
    for bits in 32 64; do
        arch=i386 cpu=i686 link=x86 out=$1
        if [[ $bits == 64 ]]; then arch=i386:x86-64 cpu=x86_64 link=x64 out=$2; fi
        printf "%s\n" "LIBRARY user32.dll" EXPORTS RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 ShowWindow@8 \
            PeekMessageW@20 TranslateMessage@4 DispatchMessageW@4 GetKeyState@4 GetKeyboardState@4 DestroyWindow@4 >"$work/user32.def"
        printf "%s\n" "LIBRARY kernel32.dll" EXPORTS GetTickCount@0 Sleep@4 OutputDebugStringA@4 ExitProcess@4 GetModuleHandleW@4 >"$work/kernel32.def"
        if [[ $bits == 64 ]]; then sed -i -E "s/@[0-9]+$//" "$work"/*.def; fi
        for dll in user32 kernel32; do llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"; done
        clang --target="$cpu-w64-windows-gnu" -isystem "${MINGW_INCLUDE:?}" -Os -ffreestanding -fno-stack-protector \
            -Wall -Wextra -Werror "${flags[@]}" -c "$(dirname "$0")/windows_lock_keys.c" -o "$work/locks.obj"
        lld-link /machine:$link /nodefaultlib /subsystem:console /entry:start /out:"$out" "$work/locks.obj" "$work"/*.lib
    done
    exit 0
fi
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassW CreateWindowExW DefWindowProcW GetMessageW TranslateMessage \
    DispatchMessageW SetTimer GetKeyState >"$work/user32.def"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess >"$work/kernel32.def"
for dll in user32 kernel32; do llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"; done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_numpad.c" -o "$work/numpad.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work"/numpad.obj "$work"/{user32,kernel32}.lib
