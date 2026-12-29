#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
exec bash "$(dirname "$0")/build-native-window.sh" lockkeys native_lock_keys.rs "${1:?output}"
