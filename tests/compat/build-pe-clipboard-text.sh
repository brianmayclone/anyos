#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the probe for text on the clipboard: build-pe-clipboard-text.sh PE32+.exe PE32.exe
# Needs MinGW-w64 for both widths.
set -euo pipefail
source=$(dirname "$0")/windows_clipboard_text.c
x86_64-w64-mingw32-gcc-posix -O2 -Wall -Wextra -Werror -static "$source" -o "$1"
i686-w64-mingw32-gcc-posix -O2 -Wall -Wextra -Werror -static "$source" -o "$2"
