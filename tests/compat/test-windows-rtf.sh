#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
here=$(dirname "$0")
python3 "$here/../../libs/libwxecore/win32/codepages.py" "$tmp/codepages.inc"
cc -std=c11 -Wall -Wextra -Werror -fsanitize=undefined -fno-sanitize-recover=all \
    -I"$tmp" "$here/windows_rtf_text.c" -o "$tmp/rtf"
"$tmp/rtf" "$@"
