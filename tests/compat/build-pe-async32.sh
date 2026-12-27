#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
src=$(dirname "$0")
out=$1
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
lib() {
    name=$1; shift
    printf '%s\n' "LIBRARY $name.dll" EXPORTS "$@" >"$work/$name.def"
    llvm-dlltool -m i386 -k -d "$work/$name.def" -l "$work/$name.lib"
}
lib kernel32 ExitProcess@4 GetLastError@0 CreateFileW@28 WriteFile@20 ReadFile@20 ReadFileEx@20 WriteFileEx@20 \
    GetOverlappedResult@16 CancelIo@4 CloseHandle@4 SleepEx@8 CreateEventW@16 SetEvent@4 WaitForSingleObject@8 \
    WaitForSingleObjectEx@12 WaitForMultipleObjectsEx@20 SignalObjectAndWait@16 QueueUserAPC@12 \
    RegisterWaitForSingleObject@24 UnregisterWaitEx@8 GetTickCount@0 CreateToolhelp32Snapshot@8 \
    Process32First@8 Process32Next@8 GetCurrentProcessId@0 GetCurrentThreadId@0 \
    CreateThread@24 GetExitCodeThread@8 GetThreadIOPendingFlag@8
lib winmm timeSetEvent@20 timeKillEvent@4
lib user32 EnumDisplaySettingsA@12
# WSOCK32 is imported by ordinal in most programs.
printf '%s\n' 'LIBRARY wsock32.dll' EXPORTS 'WSAStartup@8 @115 NONAME' 'gethostname@8 @57 NONAME' \
    'gethostbyname@4 @52 NONAME' 'inet_ntoa@4 @11 NONAME' 'inet_addr@4 @10 NONAME' >"$work/wsock32.def"
llvm-dlltool -m i386 -k -d "$work/wsock32.def" -l "$work/wsock32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$src/windows_async32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/async32.exe" \
    "$work/client.obj" "$work"/*.lib
