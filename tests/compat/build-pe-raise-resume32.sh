#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-raise-resume32.sh OUT32
set -euo pipefail
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror -msse2 \
    "$(dirname "$0")/windows_raise_resume32.c" -o "${1:?output executable}"
