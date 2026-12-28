#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-display-config.sh OUT32 OUT64
set -euo pipefail
source="$(dirname "$0")/windows_display_config.c"
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$1" -luser32
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$2" -luser32
