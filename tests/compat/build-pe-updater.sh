#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-updater.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # machine target arch out
    local libs=()
    while read -r dll names; do
        [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done <<'L'
kernel32 ExitProcess@4 GetLastError@0 GetTempPathW@8 GetTempFileNameW@16 CreateFileW@28 WriteFile@20 CloseHandle@4 GetFileAttributesW@4 SetFileAttributesW@8 GetFileInformationByHandleEx@16 SetFileInformationByHandle@16 GetCommandLineW@0 GetModuleFileNameW@12 GetEnvironmentVariableW@12 SetEnvironmentVariableW@8 WaitForSingleObject@8 GetExitCodeProcess@8
advapi32 OpenProcessToken@12 CreateProcessAsUserW@44
userenv CreateEnvironmentBlock@12 DestroyEnvironmentBlock@4 EnterCriticalPolicySection@4 LeaveCriticalPolicySection@4
shlwapi PathIsPrefixW@8 PathAddExtensionW@8
user32 CharUpperBuffW@8
winhttp WinHttpCheckPlatform@0 WinHttpCrackUrl@16 WinHttpCreateUrl@16 WinHttpGetDefaultProxyConfiguration@4 WinHttpDetectAutoProxyConfigUrl@8 WinHttpTimeFromSystemTime@8 WinHttpTimeToSystemTime@8
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_updater.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
