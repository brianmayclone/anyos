#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-audio-compression.sh OUT32 OUT64
set -euo pipefail
source="$(dirname "$0")/windows_audio_compression.c"
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$1" -lmsacm32
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$2" -lmsacm32
