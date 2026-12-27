#!/bin/sh
# SPDX-License-Identifier: MIT
# Usage: build-pe-many-dialogs.sh OUTPUT [32]. Needs MinGW-w64.
set -eu
out=${1:?output executable}
cpu=x86_64
[ "${2:-64}" = 32 ] && cpu=i686
"$cpu-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror "$(dirname "$0")/windows_many_dialogs.c" -o "$out"
