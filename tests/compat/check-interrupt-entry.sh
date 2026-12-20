#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Check the linked kernel so a stale NASM object cannot pass this regression.
set -euo pipefail
kernel=${1:-build/kernel/x86_64-anyos/release/anyos_kernel.elf}
for entry in irq_common_stub isr_common_stub; do
    first=$(LC_ALL=C objdump -d --no-show-raw-insn --disassemble="$entry" "$kernel" |
        awk -v sym="<$entry>:" '$2 == sym { getline; print $2; exit }')
    if [[ $first != cld ]]; then
        echo "$entry expected cld before any branch into Rust, found ${first:-no symbol}" >&2
        exit 1
    fi
    echo "$entry clears DF on entry"
done
