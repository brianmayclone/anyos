#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-gdi-drawing.sh [GDI.exe [GDIPLUS.exe]], CC selects a 64-bit MinGW compiler
set -euo pipefail
cc=${CC:-x86_64-w64-mingw32-gcc}
here=$(dirname "$0")
"$cc" -O2 -Wall -Wextra -Werror "$here/windows_gdi_drawing.c" -o "${1:-gdi_drawing64.exe}" -lgdi32 -lusp10
"$cc" -O2 -Wall -Wextra -Werror "$here/windows_gdip_metafile.c" -o "${2:-gdip_metafile64.exe}" -lgdi32 -lgdiplus
