#!/usr/bin/env bash
# test-host.sh --manifest-path PATH [cargo-test-args...]: runs the tests of a
# package on this computer. It starts outside the repository, so the settings
# for anyOS in .cargo do not apply.
set -euo pipefail

if [[ "${1:-}" != "--manifest-path" || $# -lt 2 ]]; then
  echo "Usage: scripts/test-host.sh --manifest-path PATH [cargo-test-args...]" >&2
  exit 2
fi
manifest_path="$(realpath "$2")"
shift 2

cd "${TMPDIR:-/tmp}"
cargo test --manifest-path "$manifest_path" "$@"
