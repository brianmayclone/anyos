#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-session-number.sh PE32.exe PE32+.exe
set -euo pipefail
out32=$(realpath -m "$1") out64=$(realpath -m "$2")
cd "$(dirname "$0")"; t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetCommandLineW@0 GetCurrentProcessId@0 ProcessIdToSessionId@8 WTSGetActiveConsoleSessionId@0 GetModuleFileNameW@12 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 Sleep@4 CreateFileW@28 ReadFile@20 WriteFile@20 DeleteFileW@4 GetLastError@0 SetLastError@4'
    [user32]='MessageBoxW@16'
    [advapi32]='OpenSCManagerW@12 CreateServiceW@52 StartServiceW@12 DeleteService@4 StartServiceCtrlDispatcherW@4 RegisterServiceCtrlHandlerW@8 SetServiceStatus@8 OpenProcessToken@12 GetTokenInformation@20'
)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$out32; else machine=i386:x86-64 target=x86_64 link=x64 out=$out64; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<< "$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list > "$t/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$t/$dll.def" -l "$t/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar \
        -mno-stack-arg-probe -Wall -Wextra -Werror -Wno-missing-braces -c windows_session_number.c -o "$t/a.obj"
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$out" "$t/a.obj" "$t"/*.lib
done
