#!/bin/bash
# Copyright (c) 2024-2026 Christian Moeller
#
# This project is open source and community-driven.
# Contributions are welcome! See README.md for details.
#
# SPDX-License-Identifier: MIT

# Clean anyOS build results
# Usage: scripts/clean.sh [--all [--yes]]
#
#   (no args)  Remove what the build made: programs, system folder and the
#              images anyos-uefi.img and anyos.iso, with everything saved in
#              them. Keeps the configuration and all other files in build/.
#   --all      Delete the whole build folder, including virtual disks and your
#              own files in it. Asks first; --yes answers for scripts.

set -euo pipefail

BUILD_DIR="$(cd "$(dirname "$0")/.." && pwd)/build"

usage() { sed -n '/^# Usage/,/^$/s/^# \{0,1\}//p' "$0"; }

ALL=0; YES=0
for arg in "$@"; do
    case "$arg" in
        --all) ALL=1 ;;
        --yes) YES=1 ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done
if [ "$YES" -eq 1 ] && [ "$ALL" -eq 0 ]; then usage >&2; exit 2; fi

if [ ! -d "$BUILD_DIR" ]; then
    echo "Nothing to clean (no build directory)"
    exit 0
fi

if [ "$ALL" -eq 1 ]; then
    if [ "$YES" -eq 0 ]; then
        echo "This deletes $BUILD_DIR ($(du -sh "$BUILD_DIR" 2>/dev/null | cut -f1)) with all virtual disks in it."
        read -r -p "Delete it? [y/N] " answer || answer=""
        case "$answer" in y|Y|yes) ;; *) echo "Nothing deleted."; exit 1 ;; esac
    fi
    rm -rf "$BUILD_DIR"
    echo "Done. Run: bash scripts/build.sh"
    exit 0
fi

# Only names that the build itself creates (CMakeLists.txt, cmake/).
cd "$BUILD_DIR"
rm -rf kernel user-target dll-target shlib-target shlib drv-target drivers \
    buildsystem cxx_programs uefi-boot sysroot media video driver-test \
    amdgpu gpu-init graphics-service axe-runtime iso-accounts wxe-nine32 wxe-d3d11 wxe-d3d11-32 \
    mxe-host mxe-mesa mxe-a64 mxe-libraries mxe-libraries-arm64 mxe-libraries-x86_64
rm -f ./*.stamp ./*.o stage1.bin stage2.bin ap_trampoline.bin boot_font.bin \
    bootx64.efi iso-lxe.tar system-manifest.json mcp-bundles.tsv \
    anyos.img anyos-uefi.img anyos-kunit.img anyos-arm64.img anyos.iso
echo "Done. Run: bash scripts/build.sh"
