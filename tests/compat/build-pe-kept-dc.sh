#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-kept-dc.sh OUT64
set -euo pipefail
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$(dirname "$0")/windows_kept_dc.c" -o "$1" -lgdi32
