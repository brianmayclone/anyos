#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
case ${2:-lockkeys} in
    lockkeys) source_file=native_lock_keys.rs ;;
    radio) source_file=native_radio_enter.rs ;;
    *) echo "usage: $0 output [lockkeys|radio]" >&2; exit 2 ;;
esac
exec bash "$(dirname "$0")/build-native-window.sh" lockkeys "$source_file" "${1:?output}"
