#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-message-pairs.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetCommandLineW@0 GetModuleFileNameW@12 GetModuleHandleW@4 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 TerminateProcess@8 CloseHandle@4 GetCurrentProcessId@0 GetLastError@0 SetLastError@4 GetTickCount@0 Sleep@4'
    [user32]='RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 DestroyWindow@4 IsWindow@4 GetWindowThreadProcessId@8 PeekMessageW@20 GetMessageW@16 DispatchMessageW@4 SendMessageW@16 SendMessageA@16 PostMessageW@16 SendNotifyMessageW@16 SendMessageTimeoutW@28 InSendMessage@0 MsgWaitForMultipleObjects@20'
)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$1; else machine=i386:x86-64 target=x86_64 link=x64 out=$2; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$tmp/$dll.def"
        llvm-dlltool -m $machine -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe \
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/windows_message_pairs.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
