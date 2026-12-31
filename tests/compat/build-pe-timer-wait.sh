#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# [MINUTES=n] build-pe-timer-wait.sh OUT64 OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names="ExitProcess:4 CreateWaitableTimerW:12 SetWaitableTimer:24 CancelWaitableTimer:4 CloseHandle:4
WaitForSingleObject:8 CreateThread:24 Sleep:4 GetTickCount:0 GetSystemTimeAsFileTime:4
OpenWaitableTimerW:12 OpenWaitableTimerA:12 GetLastError:0"
build() {
    printf 'LIBRARY kernel32.dll\nEXPORTS\n' >"$work/k.def"
    for n in $names; do
        if [ "$1" = i386 ]; then echo "${n%:*}@${n#*:}"; else echo "${n%:*}"; fi
    done >>"$work/k.def"
    llvm-dlltool -k -m "$1" -d "$work/k.def" -l "$work/k.lib"
    clang --target="$2" -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror ${MINUTES:+-DMINUTES=$MINUTES} \
        -c "$(dirname "$0")/windows_timer_wait.c" -o "$work/t.obj"
    lld-link /nodefaultlib /safeseh:no /entry:entry /subsystem:console "/out:$3" "$work/t.obj" "$work/k.lib"
}
build i386:x86-64 x86_64-pc-windows-msvc "${1:-timer64.exe}"
build i386 i686-pc-windows-msvc "${2:-timer32.exe}"
