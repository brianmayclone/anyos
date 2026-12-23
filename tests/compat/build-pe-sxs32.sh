#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Writes a drive C tree: sxs32/{sxs32.exe,plugin.dll,second.dll} and Windows/WinSxS.
set -euo pipefail
out=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
token=0123456789abcdef
store=$out/Windows/WinSxS
good=$store/x86_anyos.sxsprobe_${token}_1.0.2.0_none_0000000000000001
policy=$store/x86_policy.1.0.anyos.sxsprobe_${token}_1.0.2.0_none_0000000000000002
mkdir -p "$out/sxs32" "$good" "$policy"
identity() { printf '<assemblyIdentity type="%s" name="%s" %s processorArchitecture="x86" publicKeyToken="%s"/>' "$1" "$2" "$3" "$token"; }
root='<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">'
printf '%s<dependency><dependentAssembly>%s</dependentAssembly></dependency></assembly>' "$root" \
    "$(identity win32 anyOS.SxsProbe 'version="1.0.1.0"')" >"$work/app.manifest"
printf '%s%s<file name="sxsprobe.dll" hash="00" hashalg="SHA1"/></assembly>' "$root" \
    "$(identity win32 anyOS.SxsProbe 'version="1.0.2.0"')" >"$good/probe.manifest"
printf '%s%s<dependency><dependentAssembly>%s<bindingRedirect oldVersion="1.0.0.0-1.0.1.9" newVersion="1.0.2.0"/></dependentAssembly></dependency></assembly>' \
    "$root" "$(identity win32-policy policy.1.0.anyOS.SxsProbe 'version="1.0.2.0"')" "$(identity win32 anyOS.SxsProbe '')" >"$policy/1.0.2.0.policy"
printf '%s\n' '1 24 "app.manifest"' >"$work/app.rc"
(cd "$work" && llvm-rc /fo app.res app.rc)
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS FindActCtxSectionStringW@20 GetModuleHandleA@4 GetModuleFileNameA@12 \
    LoadLibraryA@4 GetLastError@0 GetProcAddress@8 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
build() {
    local role=$1 file=$2
    shift 2
    clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror \
        "-D$role" -c "$(dirname "$0")/windows_sxs32.c" -o "$work/$role.obj"
    lld-link /machine:x86 /nodefaultlib /subsystem:console /implib:"$work/$role.lib" /out:"$file" "$@" "$work/$role.obj" "$work/kernel32.lib"
}
build SHARED "$good/sxsprobe.dll" /dll /entry:DllMain@12 /export:_Shared@0
build SECOND "$out/sxs32/second.dll" /dll /entry:DllMain@12 /export:_Second@0 "$work/SHARED.lib"
build PLUGIN "$out/sxs32/plugin.dll" /dll /entry:DllMain@12 /export:_Value@0 "$work/SHARED.lib" "$work/SECOND.lib"
build MAIN "$out/sxs32/sxs32.exe" /entry:mainCRTStartup "$work/SHARED.lib" "$work/app.res"
