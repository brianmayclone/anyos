#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-hardware-profile.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_hardware_profile.c
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$1" -lnetapi32
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$2" -lnetapi32
