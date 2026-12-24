#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-manifest-com.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetModuleFileNameW:12 GetCommandLineW:0 CreateFileW:28 WriteFile:20 DeleteFileW:4 CloseHandle:4
    CreateProcessW:40 WaitForSingleObject:8 GetExitCodeProcess:8 FindResourceW:12 LoadResource:8 LockResource:4 SizeofResource:8)
ole32=(CoInitializeEx:8 CoGetPSClsid:8 CoGetClassObject:20)
# Optional, so that the first run starts without the assembly.
printf '%s' '<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><dependency optional="yes"><dependentAssembly>' \
    '<assemblyIdentity type="win32" name="manifestcom" version="1.0.0.0"/></dependentAssembly></dependency></assembly>' >"$work/app.manifest"
printf '%s\n' '1 24 "app.manifest"' '1 10 "server.dll"' >"$work/app.rc"
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 ole32; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -DSERVER -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_manifest_com.c" -o "$work/server.obj"
    printf 'LIBRARY manifestcom.dll\nEXPORTS\nDllGetClassObject\n' >"$work/server.def"
    lld-link /dll /machine:"$link" /nodefaultlib /safeseh:no /noimplib /entry:DllMain /def:"$work/server.def" \
        /out:"$work/server.dll" "$work/server.obj"
    (cd "$work" && llvm-rc /fo app.res app.rc)
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_manifest_com.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" "$work/app.res" \
        "$work/kernel32.lib" "$work/ole32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-manifestcom64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-manifestcom32.exe}"
