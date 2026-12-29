#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-child-thread.sh OUT32 OUT64 [creation]. MINGW_INCLUDE is the folder of windows.h.
# 32 bits do not create a child in a window of another thread yet.
set -euo pipefail
case ${3:-destruction} in
    destruction) probe=windows_child_thread.c ;;
    creation) probe=windows_child_thread_create.c ;;
    *) echo "Expected creation or destruction" >&2; exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetLastError@0 GetCurrentThreadId@0 GetModuleHandleW@4 CreateThread@24 CreateEventW@16 SetEvent@4 GetTickCount@0 CloseHandle@4 InterlockedIncrement@4 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY USER32.dll' EXPORTS IsWindow@4 GetWindowThreadProcessId@8 GetParent@4 DestroyWindow@4 DefWindowProcW@16 CreateWindowExW@48 PeekMessageW@20 GetMessageW@16 DispatchMessageW@4 RegisterClassW@4 MsgWaitForMultipleObjects@20 PostQuitMessage@4 SendMessageW@16 PostMessageW@16 >"$tmp/user32.def"
printf '%s\n' 'LIBRARY msvcrt.dll' EXPORTS printf puts fflush >"$tmp/msvcrt.def"
printf '%s\n' '__declspec(dllimport) void __stdcall ExitProcess(unsigned);' 'int main(void);' \
    'void __main(void) {}' 'void start(void) { ExitProcess((unsigned)main()); }' >"$tmp/start.c"
for target in i686 x86_64; do
    arch=i386 output=$1 flags=(/machine:x86 /safeseh:no)
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2 flags=(/machine:x64)
        sed -i -E 's/@[0-9]+$//; /^InterlockedIncrement$/d' "$tmp"/*.def
    fi
    for def in "$tmp"/*.def; do llvm-dlltool -m "$arch" -k -d "$def" -l "${def%.def}.lib"; done
    for source in "$(dirname "$0")/$probe" "$tmp/start.c"; do
        clang --target="$target-w64-windows-gnu" -isystem "${MINGW_INCLUDE:-/usr/share/mingw-w64/include}" -D__USE_MINGW_ANSI_STDIO=0 \
            -Os -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror -c "$source" -o "$tmp/$(basename "$source" .c).obj"
    done
    lld-link /nodefaultlib /subsystem:console /entry:start "${flags[@]}" /out:"$output" "$tmp"/*.obj "$tmp"/*.lib
done
