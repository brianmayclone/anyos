#!/usr/bin/env bash
# Stand-alone IPersistStream probes. Pass a second output path to also build PE32+.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
make_imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        if [[ $machine == x86 ]]; then
            printf ' %s\n' "$@"
        else
            printf ' %s\n' "${@%@*}"
        fi
    } > "$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build_persist() {
    local out=$1 target=$2 machine=$3 arch=$4
    make_imports kernel32 GetModuleHandleA@4 GetProcAddress@8 ExitProcess@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 CloseHandle@4
    make_imports shell32 GetCurrentProcessExplicitAppUserModelID@4 SetCurrentProcessExplicitAppUserModelID@4 SHGetFolderLocation@20 SHGetSpecialFolderLocation@12 SHGetDesktopFolder@4 SHBindToParent@16 SHCreateItemFromIDList@12 SHCreateItemFromParsingName@16 SHParseDisplayName@20 SHGetPathFromIDListEx@16 SHGetMalloc@4 SHGetPathFromIDListA@8 SHGetPathFromIDListW@8 ILFindLastID@4 ILRemoveLastID@4 ILCloneFirst@4 ILClone@4 ILCombine@8 ILCreateFromPathW@4 ILFree@4
    make_imports urlmon MkParseDisplayNameEx@16
    make_imports ole32 CoIncrementMTAUsage@4 CoDecrementMTAUsage@4 CoGetApartmentType@8 \
        CoInitializeEx@8 CoUninitialize@0 CoCreateInstance@20 CoRegisterClassObject@20 CoRevokeClassObject@4 \
        OleLoadFromStream@12 OleSaveToStream@8 ReadClassStm@8 WriteClassStm@8 \
        MkParseDisplayName@16 CreateBindCtx@8 GetRunningObjectTable@8 CreateItemMoniker@12 CreateFileMoniker@8 CreateClassMoniker@8 CoTaskMemFree@4
    clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_persist.c" -o "$work/persist.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/persist.obj" "$work/kernel32.lib" "$work/shell32.lib" "$work/urlmon.lib" "$work/ole32.lib"
}
build_persist "$1" i686 x86 i386
if [[ -n ${2:-} ]]; then
    build_persist "$2" x86_64 x64 i386:x86-64
fi
