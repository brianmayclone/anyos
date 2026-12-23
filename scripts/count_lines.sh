#!/usr/bin/env bash
# Count the source lines of anyOS, with and without comments and blank lines.
# Usage: ./scripts/count_lines.sh
exec python3 "$(dirname "$0")/count_lines.py" "$@"
