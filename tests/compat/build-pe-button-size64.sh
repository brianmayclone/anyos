#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
"${MINGW_CC:-x86_64-w64-mingw32-clang}" -Os -Wall -Wextra -Werror \
    -ffreestanding -fno-stack-protector -nostdlib -Wl,--no-insert-timestamp,-e,mainCRTStartup \
    "$(dirname "$0")/windows_button_size64.c" -o "${1:-button-size64.exe}" -luser32 -lkernel32
