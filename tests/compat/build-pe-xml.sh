#!/usr/bin/env bash
# Stand-alone XMLDOM probes. Pass a second output path to also build PE32+.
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
build_xml() {
    local out=$1 target=$2 machine=$3 arch=$4
    make_imports kernel32 GetProcAddress@8 LoadLibraryA@4 GetTempPathW@8 GetTempFileNameW@16 CreateFileW@28 WriteFile@20 CloseHandle@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 DeleteFileW@4 ExitProcess@4
    make_imports ole32 CreateStreamOnHGlobal@12 CoGetMalloc@8 CoTaskMemAlloc@4 CoTaskMemRealloc@8 CoTaskMemFree@4 CLSIDFromProgID@8 CoInitializeEx@8 CoUninitialize@0 CoGetClassObject@20 CoCreateInstance@20 \
        CoEnableCallCancellation@4 CoDisableCallCancellation@4 CoCancelCall@8 OleInitialize@4 OleUninitialize@0 CoRegisterActivationFilter@4
    if [[ $machine == x86 ]]; then
        make_imports oleaut32 SysAllocString@4 SysAllocStringLen@8 SysStringLen@4 SysStringByteLen@4 SysFreeString@4 \
            VariantInit@4 VariantClear@4 VariantCopy@8 VariantChangeType@16 VariantChangeTypeEx@20 GetErrorInfo@8
    else
        # The x64 application imports OLE Automation by ordinal. Exercise
        # that path independently of the DOM's own imports by name.
        cat > "$work/oleaut32.def" <<'DEF'
LIBRARY oleaut32.dll
EXPORTS
    SysAllocString @2 NONAME
    SysAllocStringLen @4 NONAME
    SysFreeString @6 NONAME
    SysStringLen @7 NONAME
    VariantInit @8 NONAME
    VariantClear @9 NONAME
    VariantCopy @10 NONAME
    VariantChangeType @12 NONAME
    VarR8FromR4 @81 NONAME
    VariantChangeTypeEx @147 NONAME
    SysStringByteLen @149 NONAME
    GetErrorInfo @200 NONAME
DEF
        llvm-dlltool -m "$arch" -d "$work/oleaut32.def" -l "$work/oleaut32.lib"
    fi
    clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_xml.c" -o "$work/xml.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/xml.obj" "$work/kernel32.lib" "$work/ole32.lib" "$work/oleaut32.lib"
}
build_xml "$1" i686 x86 i386
if [[ -n ${2:-} ]]; then
    build_xml "$2" x86_64 x64 i386:x86-64
fi
