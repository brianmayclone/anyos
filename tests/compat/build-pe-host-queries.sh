#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-host-queries.sh OUT32 OUT64 (absolute paths)
set -euo pipefail
dlls='kernel32 advapi32 ntdll user32 shell32 ole32 uiautomationcore'
kernel32=(ExitProcess:4 CloseHandle:4 GetLastError:0 SetLastError:4 CreateEventW:16 K32QueryWorkingSetEx:12)
advapi32=(CreateProcessWithTokenW:36)
ntdll=(NtQueryObject:20 RtlGetLastNtStatus:0 RtlNtStatusToDosError:4)
user32=(CreateWindowExW:48 DestroyWindow:4 EnableWindow:8 ChildWindowFromPoint:12 ChildWindowFromPointEx:16 GetGuiResources:8)
shell32=(SHGetPropertyStoreForWindow:12)
ole32=(PropVariantClear:4)
uiautomationcore=(UiaReturnRawElementProvider:16 UiaHostProviderFromHwnd:8)
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # target, machine, output
    local dll item
    for dll in $dlls; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$2" = i386 ]; then echo "${item%:*}@${item#*:}"; else echo "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c windows_host_queries.c -o "$work/t.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/t.obj" "$work"/*.lib
}
build i686 i386 "$1"
build x86_64 i386:x86-64 "$2"
