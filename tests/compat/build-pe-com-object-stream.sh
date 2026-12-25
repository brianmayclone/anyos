#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-com-object-stream.sh PE32.exe PE32+.exe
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
kernel32 ExitProcess@4 GetModuleFileNameW@12 GetCommandLineW@0 CreateFileMappingW@24 MapViewOfFile@20 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8
ole32 CoTaskMemAlloc@4 CoTaskMemFree@4 CoInitializeEx@8 CoUninitialize@0 CoRegisterPSClsid@8 CoRegisterClassObject@20 CoMarshalInterface@24 CoUnmarshalInterface@12 CoReleaseMarshalData@4 CoGetMarshalSizeMax@24 CreateStreamOnHGlobal@12
oleaut32 SysAllocString@4 SysFreeString@4 SysStringLen@4 VariantClear@4 BSTR_UserSize@12 BSTR_UserMarshal@12 BSTR_UserUnmarshal@12 BSTR_UserFree@8 VARIANT_UserSize@12 VARIANT_UserMarshal@12 VARIANT_UserUnmarshal@12 VARIANT_UserFree@8
rpcrt4 NdrDllGetClassObject@24 NdrDllCanUnloadNow@4 NdrCStdStubBuffer_Release@8 NdrCStdStubBuffer2_Release@8 NdrStubForwardingFunction@16 NdrStubCall2@16
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_com_object_stream.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
