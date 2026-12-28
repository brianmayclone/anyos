#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-console-events.sh OUT32 OUT64. events32.dll and events64.dll beside
# them belong into C:\Users\Public of the guest.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 bits=$5
    library() {
        local dll=$1 names=("${@:2}")
        if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
        printf '%s\n' "LIBRARY $dll" EXPORTS "${names[@]}" >"$tmp/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    }
    library kernel32.dll ExitProcess@4 ExitThread@4 Sleep@4 GetTickCount@0 GetLastError@0 SetLastError@4 GetCurrentProcessId@0 \
        GetCommandLineW@0 GetModuleFileNameW@12 GetStdHandle@4 WriteFile@20 ReadFile@20 ReadConsoleW@20 \
        CreateEventW@16 SetEvent@4 WaitForSingleObject@8 CloseHandle@4 GetExitCodeProcess@8 TerminateProcess@8 \
        CreateProcessW@40 CreateToolhelp32Snapshot@8 Process32FirstW@8 Process32NextW@8 Thread32First@8 \
        Thread32Next@8 SetConsoleCtrlHandler@8 GenerateConsoleCtrlEvent@8 \
        LoadLibraryW@4 GetModuleHandleW@4
    library advapi32.dll OpenProcessToken@12 CreateRestrictedToken@36 CreateProcessAsUserW@44
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_console_events.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /safeseh:no /out:"$out" \
        "$tmp/test.obj" "$tmp/kernel32.dll.lib" "$tmp/advapi32.dll.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_console_events_dll.c" -o "$tmp/dll.obj"
    lld-link /machine:"$machine" /nodefaultlib /dll /noimplib /entry:start /safeseh:no /out:"$(dirname "$out")/events$bits.dll" \
        "$tmp/dll.obj" "$tmp/kernel32.dll.lib"
}
build x86 i686 i386 "$1" 32
build x64 x86_64 i386:x86-64 "$2" 64
