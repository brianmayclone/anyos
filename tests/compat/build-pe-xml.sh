#!/usr/bin/env bash
# Stand-alone, offline PE32 XMLDOM probe. No Windows SDK or external DLLs.
set -euo pipefail
out=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
make_imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        printf ' %s\n' "$@"
    } > "$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
make_imports kernel32 GetTempPathW@8 GetTempFileNameW@16 CreateFileW@28 WriteFile@20 CloseHandle@4 DeleteFileW@4
make_imports ole32 CLSIDFromProgID@8 CoInitializeEx@8 CoUninitialize@0 CoGetClassObject@20 CoCreateInstance@20 \
    CoEnableCallCancellation@4 CoDisableCallCancellation@4 CoCancelCall@8
make_imports oleaut32 SysAllocString@4 SysAllocStringLen@8 SysStringLen@4 SysStringByteLen@4 SysFreeString@4 \
    VariantInit@4 VariantClear@4
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_xml.c" -o "$work/xml.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/xml.obj" "$work/kernel32.lib" "$work/ole32.lib" "$work/oleaut32.lib"
