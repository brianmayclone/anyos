#!/bin/bash
# Linux x86-64 host only. Limit compilation and execution together.
set -euo pipefail
cd "$(dirname "$0")/../../.."
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
timeout -k 5s 110s bash -euo pipefail -c '
    cc -O2 -fno-strict-aliasing -w -c tests/drivers/nt/gpusim.c -o "$1/card.o"
    rustc --edition 2021 --test -C link-arg="$1/card.o" tests/drivers/nt/wddm_driver.rs -o "$1/test"
    "$1/test" --exact wddm_lifecycle::two_programs_share_the_display | tee "$1/result"
    grep -Fq "test result: ok. 1 passed; 0 failed;" "$1/result"
' bash "$dir"
