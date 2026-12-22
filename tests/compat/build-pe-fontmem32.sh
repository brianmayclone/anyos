#!/bin/sh
# SPDX-License-Identifier: MIT
# Embed a local regular DejaVu Sans TTF for a private WXE run. Expect exit 0.
set -eu
src=$(dirname "$0")
out=${1:?output directory}
font=${2:-/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf}
if [ ! -r "$font" ]; then
    echo "Supply a readable DejaVuSans.ttf as the second argument" >&2
    exit 1
fi
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS AddFontMemResourceEx@16 RemoveFontMemResourceEx@4 \
    CreateCompatibleDC@4 CreateFontW@56 SelectObject@8 GetFontData@20 \
    DeleteObject@4 DeleteDC@4 >"$work/gdi32.def"
for dll in kernel32 gdi32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done

# Writable input lets the client check that the registration owns its copy.
cp "$font" "$work/font.ttf"
(
    cd "$work"
    clang --target=i686-pc-windows-msvc -c -x assembler -o font.obj - <<'ASM'
# Data only, no exception handlers.
.def @feat.00; .scl 3; .type 0; .endef
.set @feat.00, 1
.data
.p2align 2
.globl _font_data
_font_data:
.incbin "font.ttf"
.globl _font_size
_font_size:
.long _font_size - _font_data
ASM
)
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$src/windows_fontmem32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/fontmem32.exe" "$work/client.obj" "$work/font.obj" "$work"/*.lib
