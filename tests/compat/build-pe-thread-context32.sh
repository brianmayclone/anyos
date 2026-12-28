#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-thread-context32.sh OUT32
set -euo pipefail
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$(dirname "$0")/windows_thread_context32.c" -o "$1"
