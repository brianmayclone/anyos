#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-program-icon.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Two icons with 32 x 32 pixels of one color, the first is the blue one.
python3 - "$work" <<'PY'
import struct, sys
for name, color in ("blue", (255, 96, 0, 255)), ("red", (0, 0, 224, 255)):
    image = struct.pack("<IiiHHIIiiII", 40, 32, 64, 1, 32, 0, 0, 0, 0, 0, 0) + bytes(color) * 1024 + bytes(128)
    with open(f"{sys.argv[1]}/{name}.ico", "wb") as file:
        file.write(struct.pack("<HHHBBBBHHII", 0, 1, 1, 32, 32, 0, 0, 1, 32, len(image), 22) + image)
PY
printf '1 ICON "blue.ico"\n2 ICON "red.ico"\n' >"$work/test.rc"
(cd "$work" && llvm-rc /fo test.res test.rc)
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    declare -A names=(
        [kernel32]="ExitProcess@4 GetModuleHandleW@4 GetCommandLineW@0 GetLastError@0 SetLastError@4"
        [user32]="LoadIconW@8 RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 SendMessageW@16 GetMessageW@16
            DispatchMessageW@4 TranslateMessage@4 PostQuitMessage@4 DialogBoxIndirectParamW@20 EndDialog@8"
    )
    local libs=()
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_program_icon.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:windows /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work/test.res" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
