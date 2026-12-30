#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-game-calls32.sh OUT32
set -euo pipefail
source=$(dirname "$0")/windows_game_calls32.c
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra "$source" -o "$1" -lgdi32 -lwinmm
