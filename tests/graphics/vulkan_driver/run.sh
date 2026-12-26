#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# run.sh [LAYERS]: the Vulkan driver of libgl on this computer, drawn by the
# processor. LAYERS is the folder with VkLayer_khronos_validation.json; any
# message of that layer is a failure.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(realpath "$here/../../..")
export VK_DRIVER_FILES=${VK_DRIVER_FILES:-/usr/share/vulkan/icd.d/lvp_icd.json} VK_ICD_FILENAMES=${VK_DRIVER_FILES:-/usr/share/vulkan/icd.d/lvp_icd.json}
out=$root/build/vulkan-driver-test
mkdir -p "$out"
if [ $# -gt 0 ]; then
    export VK_LAYER_PATH=$1 VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LAYER_VALIDATE_SYNC=1
fi
cd "$here"
cargo +stable test --quiet --target "$(rustc +stable -vV | sed -n 's/^host: //p')" --target-dir "$out" -- --nocapture --test-threads=1 2>&1 | tee "$out/log"
! grep -q 'Validation Error\|VUID-\|SYNC-HAZARD' "$out/log"
