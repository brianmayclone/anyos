#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: bash tests/compat/build-windows-start-watch.sh OUTPUT ABS_PATH_TO_ANYELF
set -euo pipefail
out=$(realpath -m "${1:?output}")
export ANYELF="${2:?absolute path to anyelf}"
cd "$(dirname "$0")/../.."
exec bash tests/compat/build-native-window.sh startwatch windows_start_watch.rs "$out"
