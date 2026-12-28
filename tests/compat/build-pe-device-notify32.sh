#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-device-notify32.sh OUT32
set -euo pipefail
i686-w64-mingw32-gcc-posix -Os -s -nostdlib -ffreestanding -fno-stack-protector -D_M_IX86=600 -Wall -Wextra -Werror \
    -Wl,-e,_mainCRTStartup -Wl,--subsystem,console "$(dirname "$0")/windows_device_notify.c" -o "$1" -lkernel32 -luser32
