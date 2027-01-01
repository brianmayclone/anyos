#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-pipe-wait.sh OUT64 OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names="VirtualAlloc:16 VirtualProtect:16 VirtualFree:12 ExitProcess:4 GetLastError:0 CreateNamedPipeW:32 ConnectNamedPipe:8 DisconnectNamedPipe:4 SetNamedPipeHandleState:16
GetNamedPipeHandleStateW:28 PeekNamedPipe:24 WaitNamedPipeW:8 TransactNamedPipe:28 CreateFileW:28 ReadFile:20 WriteFile:20
CloseHandle:4 CreateEventW:16 WaitForSingleObject:8 GetOverlappedResult:16 CancelIoEx:8 CreateIoCompletionPort:16
GetQueuedCompletionStatus:20 CreateThread:24 GetExitCodeThread:8 Sleep:4
SleepEx:8 SetEvent:4 WaitForMultipleObjects:16 SetLastError:4 CancelIo:4 ReadFileEx:20 WriteFileEx:20"
build() {
    printf 'LIBRARY kernel32.dll\nEXPORTS\n' >"$work/k.def"
    for n in $names; do
        if [ "$1" = i386 ]; then echo "${n%:*}@${n#*:}"; else echo "${n%:*}"; fi
    done >>"$work/k.def"
    llvm-dlltool -k -m "$1" -d "$work/k.def" -l "$work/k.lib"
    clang --target="$2" -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_pipe_wait.c" -o "$work/t.obj"
    lld-link /nodefaultlib /safeseh:no /entry:entry /subsystem:console "/out:$3" "$work/t.obj" "$work/k.lib"
}
build i386:x86-64 x86_64-pc-windows-msvc "${1:-pipe64.exe}"
build i386 i686-pc-windows-msvc "${2:-pipe32.exe}"
