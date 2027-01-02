#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Requires Wine's widl (or WIDL=/path/to/widl). Copy all four files to
# C:\game on a disposable WXE guest and run tlb32.exe. Expect exit 0.
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
compiler=$(command -v "${WIDL:-widl}")
compiler=$(realpath "$compiler")
cd "$tmp"
cat >probe.idl <<'IDL'
[uuid(54e6e981-6345-42ef-b601-f35b72500718), version(4.2), lcid(0x409), helpstring("WXE TypeLib probe")]
library WxeProbe {
    typedef [uuid(1bea220a-e772-4420-a265-ca54ebbc73ba)] enum ProbeColor { Green=1, Yellow=2 } ProbeColor;
};
IDL
"$compiler" -m32 -t -o lib32.tlb probe.idl
python3 - <<'PY'
from pathlib import Path
from struct import unpack_from, pack_into
data = bytearray(Path("lib32.tlb").read_bytes())
assert data[:4] == b"MSFT"
assert unpack_from("<I", data, 16)[0] == 0x409
assert unpack_from("<I", data, 24)[0] == 0x20004
assert unpack_from("<I", data, 32)[0] == 1
# Keep the resource and its directory well formed but move the LIBID
# outside its GUID segment so checking only the signature is insufficient.
pack_into("<I", data, 8, 0x7ffffff8)
Path("bad32.tlb").write_bytes(data)
PY
cp lib32.tlb "$out/"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 FreeLibrary@4 \
    GetProcAddress@8 GetModuleHandleW@4 >kernel32.def
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegOpenKeyExW@20 RegQueryValueExW@24 \
    RegCloseKey@4 RegDeleteTreeW@8 >advapi32.def
printf '%s\n' 'LIBRARY oleaut32.dll' EXPORTS 'LoadTypeLib@8 @161 NONAME' \
    'RegisterTypeLib@12 @163 NONAME' LoadTypeLibEx@12 SysFreeString@4 >oleaut32.def
for lib in kernel32 advapi32 oleaut32; do
    llvm-dlltool -m i386 -k -d "$lib.def" -l "$lib.lib"
done
flags=(--target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror)
clang "${flags[@]}" -c "$src/windows_typelib32.c" -o main.obj
clang "${flags[@]}" -DSIDECAR -c "$src/windows_typelib32.c" -o side.obj
for name in lib32 bad32; do
    echo "1 TYPELIB \"$name.tlb\"" >probe.rc
    llvm-rc /fo probe.res probe.rc
    lld-link /machine:x86 /nodefaultlib /dll /entry:DllMain@12 /implib:side.lib /out:"$out/$name.dll" \
        side.obj probe.res kernel32.lib
done
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/tlb32.exe" main.obj kernel32.lib advapi32.lib oleaut32.lib
llvm-readobj --coff-imports "$out/tlb32.exe" | awk '
    $1 == "Name:" { ole = tolower($2) == "oleaut32.dll" }
    ole && $1 == "Symbol:" && NF == 2 { found[$2]++ }
    END { if (found["(161)"] != 1 || found["(163)"] != 1) exit 1 }
'
