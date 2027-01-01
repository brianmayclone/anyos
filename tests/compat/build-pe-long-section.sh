#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-long-section.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_long_section.c
i686-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$1"
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror "$source" -o "$2"
# Four megabytes at the end of the file become a part of the last section.
python3 - "$1" "$2" <<'P'
import struct, sys
for path in sys.argv[1:]:
    image = bytearray(open(path, "rb").read())
    pe = struct.unpack_from("<I", image, 60)[0]
    count, optional = struct.unpack_from("<H", image, pe + 6)[0], struct.unpack_from("<H", image, pe + 20)[0]
    last = pe + 24 + optional + 40 * (count - 1)
    start = struct.unpack_from("<I", image, last + 20)[0]
    image += bytes((4 << 20) - 7) + b"package"
    struct.pack_into("<I", image, last + 16, len(image) - start)
    open(path, "wb").write(image)
P
