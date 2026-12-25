#!/bin/bash
# Copyright (c) 2024-2026 Christian Moeller
#
# This project is open source and community-driven.
# Contributions are welcome! See README.md for details.
#
# SPDX-License-Identifier: MIT

# Build anyOS
# Usage: ./build.sh [--clean] [--reset] [--uefi] [--iso] [--all] [--debug] [--no-cross]
#                   [--iminor] [--imajor] [--nover] [--arm64] [--image-size SIZE]

BUILD_START=$(date +%s)
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_DIR="${SCRIPT_DIR}/.."
BUILD_ROOT="${PROJECT_DIR}/build"
. "$SCRIPT_DIR/toolchain_env.sh"

CLEAN=0
RESET=0
BUILD_UEFI=0
BUILD_ISO=0
BUILD_ALL=0
DEBUG_VERBOSE=0
DEBUG_SURF=0
NO_CROSS=0
VER_MODE="patch"
ANYOS_ARCH="x86_64"
IMAGE_SIZE_MIB="4096"
# UEFI is the default boot path, but exFAT remains the system filesystem for now.
SYSTEM_FS="exfat"
SYSTEM_FS_SIZE_MIB=""
CMAKE_PASSTHROUGH=()
BASIC=0
ALLOW_MISSING=0
NINJA_JOBS=()

parse_image_size_mib() {
    local raw="$1"
    local num unit unit_lc

    if [[ ! "$raw" =~ ^([0-9]+)([mMgG]([iI]?[bB])?)?$ ]]; then
        return 1
    fi

    num=$((10#${BASH_REMATCH[1]}))
    unit="${BASH_REMATCH[2]}"
    unit_lc="${unit,,}"
    if [ "$num" -le 0 ]; then
        return 1
    fi

    case "$unit_lc" in
        ""|m|mb|mib)
            echo "$num"
            ;;
        g|gb|gib)
            echo $((num * 1024))
            ;;
        *)
            return 1
            ;;
    esac
}

i=0
argv=("$@")
while [ $i -lt ${#argv[@]} ]; do
    arg="${argv[$i]}"
    case "$arg" in
        --clean)
            CLEAN=1
            ;;
        --reset)
            RESET=1
            ;;
        --uefi)
            BUILD_UEFI=1
            ;;
        --iso)
            BUILD_ISO=1
            ;;
        --all)
            BUILD_ALL=1
            ;;
        --debug)
            DEBUG_VERBOSE=1
            ;;
        --debug-surf)
            DEBUG_SURF=1
            ;;
        --no-cross)
            NO_CROSS=1
            ;;
        --iminor)
            VER_MODE="minor"
            ;;
        --imajor)
            VER_MODE="major"
            ;;
        --nover)
            VER_MODE="none"
            ;;
        --arm64)
            ANYOS_ARCH="arm64"
            ;;
        --basic)
            BASIC=1
            ;;
        --allow-missing)
            ALLOW_MISSING=1
            ;;
        --jobs)
            i=$((i + 1))
            if [[ ! "${argv[$i]:-}" =~ ^[1-9][0-9]*$ ]]; then
                echo "Error: --jobs expects a positive number"
                exit 1
            fi
            NINJA_JOBS=(-j "${argv[$i]}")
            CMAKE_PASSTHROUGH+=("-DANYOS_HEAVY_JOBS=${argv[$i]}")
            ;;
        --image-size)
            i=$((i + 1))
            next="${argv[$i]:-}"
            if IMAGE_SIZE_PARSED=$(parse_image_size_mib "$next"); then
                IMAGE_SIZE_MIB="$IMAGE_SIZE_PARSED"
            else
                echo "Error: --image-size expects a positive size like 512M, 1024M, 5G, or 10G; got '$next'"
                exit 1
            fi
            ;;
        --image-size=*)
            val="${arg#--image-size=}"
            if IMAGE_SIZE_PARSED=$(parse_image_size_mib "$val"); then
                IMAGE_SIZE_MIB="$IMAGE_SIZE_PARSED"
            else
                echo "Error: --image-size expects a positive size like 512M, 1024M, 5G, or 10G; got '$val'"
                exit 1
            fi
            ;;
        --system-fs)
            i=$((i + 1))
            next="${argv[$i]:-}"
            case "$next" in
                exfat)
                    SYSTEM_FS="$next"
                    ;;
                *)
                    echo "Error: --system-fs currently supports only 'exfat', got '$next'"
                    exit 1
                    ;;
            esac
            ;;
        --system-fs=*)
            val="${arg#--system-fs=}"
            case "$val" in
                exfat)
                    SYSTEM_FS="$val"
                    ;;
                *)
                    echo "Error: --system-fs currently supports only 'exfat', got '$val'"
                    exit 1
                    ;;
            esac
            ;;
        --system-fs-size)
            i=$((i + 1))
            next="${argv[$i]:-}"
            if [[ "$next" =~ ^[0-9]+$ ]] && [ "$next" -gt 0 ]; then
                SYSTEM_FS_SIZE_MIB="$next"
            else
                echo "Error: --system-fs-size expects a positive integer (MiB), got '$next'"
                exit 1
            fi
            ;;
        --system-fs-size=*)
            val="${arg#--system-fs-size=}"
            if [[ "$val" =~ ^[0-9]+$ ]] && [ "$val" -gt 0 ]; then
                SYSTEM_FS_SIZE_MIB="$val"
            else
                echo "Error: --system-fs-size expects a positive integer (MiB), got '$val'"
                exit 1
            fi
            ;;
        -D*)
            # Transparent CMake pass-through — allow any -D<VAR>=<VAL>
            # flag to be forwarded to cmake without build.sh having to
            # know about it.  Example: ./build.sh -DANYOS_IMAGE_SIZE_MIB=8192
            CMAKE_PASSTHROUGH+=("$arg")
            ;;
        *)
            echo "Usage: $0 [--clean] [--reset] [--uefi] [--iso] [--all] [--debug] [--debug-surf] [--no-cross]"
            echo "       [--basic | --allow-missing] [--jobs N]"
            echo "       [--iminor] [--imajor] [--nover] [--arm64] [--image-size SIZE]"
            echo "       [--system-fs exfat]"
            echo "       [-D<VAR>=<VAL> ...]"
            echo ""
            echo "  --clean       Force full rebuild of all components"
            echo "  --reset       Force fresh disk image (destroy runtime data)"
            echo "  --uefi        Build UEFI disk image (default; accepted for compatibility)"
            echo "  --basic       Leave out the large optional parts: Android and macOS runtimes,"
            printf "                Direct3D for Windows programs, graphics service, local AI model,\n                offline Debian base\n"
            echo "  --allow-missing  Continue when tools for Direct3D, the macOS runtime, AMD's driver or the graphics service are missing"
            echo "  --jobs N      Limit parallel compile jobs (use less on small machines)"
            echo "  --iso         Build bootable ISO 9660 image (El Torito, CD-ROM)"
            echo "  --all         Build BIOS, UEFI, and ISO images"
            echo "  --debug       Enable verbose kernel debug prints"
            echo "  --debug-surf  Enable Surf browser debug logging (HTML/CSS/JS pipeline)"
            echo "  --no-cross    Disable cross-compilation (skip libc, TCC, games, curl)"
            echo "  --iminor      Increment minor version (reset patch to 0)"
            echo "  --imajor      Increment major version (reset minor and patch to 0)"
            echo "  --nover       Use the base VERSION without commit numbering"
            echo "  --arm64       Build for AArch64 (ARM64) instead of x86_64"
            echo "  --image-size  Disk image size: bare/M/MiB = MiB, G/GiB = GiB (default 4096M)"
            echo "  --system-fs   System filesystem: exfat (default; CoreFS rollout disabled)"
            echo "  -D<VAR>=<VAL>    Pass additional CMake variables through"
            exit 1
            ;;
    esac
    i=$((i + 1))
done

if [ "$ANYOS_ARCH" = "arm64" ]; then
    BUILD_DIR="${BUILD_ROOT}/arm64"
else
    BUILD_DIR="${BUILD_ROOT}"
fi

# ── Version management ──────────────────────────────────────────────────
ANYOS_VERSION=$(python3 "${PROJECT_DIR}/scripts/version.py" "$VER_MODE") || exit 1
export ANYOS_VERSION
echo "Version: ${ANYOS_VERSION}"

# CMake flags
CMAKE_EXTRA_FLAGS="-DANYOS_DEBUG_VERBOSE=$([ "$DEBUG_VERBOSE" -eq 1 ] && echo ON || echo OFF) -DANYOS_DEBUG_SURF=$([ "$DEBUG_SURF" -eq 1 ] && echo ON || echo OFF) -DANYOS_RESET=$([ "$RESET" -eq 1 ] && echo ON || echo OFF) -UANYOS_VERSION -DANYOS_ARCH=${ANYOS_ARCH} -DANYOS_IMAGE_SIZE_MIB=${IMAGE_SIZE_MIB} -DANYOS_BOOT_MODE=uefi"

# System filesystem.  Force exFAT back into CMake so existing CoreFS caches
# do not keep using the withdrawn CoreFS-root rollout.
if [ "$VER_MODE" = none ]; then
    CMAKE_EXTRA_FLAGS="$CMAKE_EXTRA_FLAGS -DANYOS_VERSION=$ANYOS_VERSION"
fi
CMAKE_EXTRA_FLAGS="$CMAKE_EXTRA_FLAGS -DANYOS_SYSTEM_FS=${SYSTEM_FS}"
CMAKE_EXTRA_FLAGS="$CMAKE_EXTRA_FLAGS -DANYOS_DUAL_PARTITION=OFF"
if [ -n "$SYSTEM_FS_SIZE_MIB" ]; then
    CMAKE_EXTRA_FLAGS="$CMAKE_EXTRA_FLAGS -DANYOS_SYSTEM_FS_SIZE_MIB=${SYSTEM_FS_SIZE_MIB}"
fi

# Keep user definitions as separate arguments, including values with spaces.
if [ "$CLEAN" -eq 1 ]; then
    echo "Cleaning build..."
    rm -rf "$BUILD_DIR" || exit $?
fi

# The marker lets a later full build return to CMake's defaults.
OPTIONAL_PARTS=(ANYOS_AMDGPU ANYOS_AXE_RUNTIME ANYOS_MXE_RUNTIME ANYOS_WXE_D3D9 ANYOS_WXE_D3D11 ANYOS_MCP_MODEL ANYOS_ISO_LXE_BASE ANYOS_GRAPHICS_SERVICE)
if [ "$BASIC" -eq 1 ]; then
    for part in "${OPTIONAL_PARTS[@]}"; do CMAKE_EXTRA_FLAGS="$CMAKE_EXTRA_FLAGS -D$part=OFF"; done
    mkdir -p "$BUILD_DIR" && touch "$BUILD_DIR/.basic"
elif [ -e "$BUILD_DIR/.basic" ]; then
    for part in "${OPTIONAL_PARTS[@]}"; do CMAKE_EXTRA_FLAGS="$CMAKE_EXTRA_FLAGS -U$part"; done
    rm -f "$BUILD_DIR/.basic"
fi

echo "Configuring build..."
mkdir -p "$BUILD_DIR"
cmake -B "$BUILD_DIR" -G Ninja $CMAKE_EXTRA_FLAGS "${CMAKE_PASSTHROUGH[@]}" "$PROJECT_DIR" 2>&1 | tee "$BUILD_DIR/configure.log"
CMAKE_RC=${PIPESTATUS[0]}
[ "$CMAKE_RC" -eq 0 ] || exit "$CMAKE_RC"

# CMake leaves out parts whose tools are missing. A complete system needs them,
# so do not let that pass unnoticed.
MISSING_PARTS=""
if [ "$BASIC" -eq 0 ] && [ "$ANYOS_ARCH" = x86_64 ]; then
    # CMake wraps long warnings, so match across line ends.
    CONFIGURED="$(tr -s ' \n' ' ' < "$BUILD_DIR/configure.log")"
    for part in "Direct3D 9 provider" "Direct3D 11 provider" "AMD's graphics driver" "graphics service"; do
        case "$CONFIGURED" in *"will not contain the $part"*) MISSING_PARTS="$MISSING_PARTS, $part" ;; esac
    done
    case "$CONFIGURED" in *"MXE: no macOS runtime"*|*"MXE: no libraries"*) MISSING_PARTS="$MISSING_PARTS, macOS runtime" ;; esac
    MISSING_PARTS="${MISSING_PARTS#, }"
fi
if [ -n "$MISSING_PARTS" ] && [ "$ALLOW_MISSING" -eq 0 ]; then
    echo ""
    echo "Stopped: the system would lack: $MISSING_PARTS"
    echo "  Install the tools:  scripts/setup_toolchain.sh --install"
    echo "  Build without them: scripts/build.sh --allow-missing (or --basic)"
    exit 1
fi

# Suppress Rust warnings and notes — only show errors
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Awarnings"

if [ "$ANYOS_ARCH" = "arm64" ]; then
    # ── ARM64 build (kernel + disk image) ─────────────────────────────
    echo "Building anyOS (ARM64)..."

    # Build kernel
    echo "  Building ARM64 kernel..."
    ninja "${NINJA_JOBS[@]}" -C "$BUILD_DIR" kernel-arm64
    BUILD_RC=$?
    if [ $BUILD_RC -ne 0 ]; then
        echo "ARM64 kernel build failed!"
        exit $BUILD_RC
    fi

    # Build ARM64 disk image (mkimage --arm64 with sysroot)
    echo "  Building ARM64 disk image..."
    ninja "${NINJA_JOBS[@]}" -C "$BUILD_DIR" arm64-image
    BUILD_RC=$?
    if [ $BUILD_RC -ne 0 ]; then
        echo "ARM64 disk image build failed!"
        exit "$BUILD_RC"
    fi

    echo "ARM64 build successful."
else
    # ── x86_64 build ────────────────────────────────────────────────────

    # Build default x86_64 image (UEFI).
    echo "Building anyOS (UEFI)..."
    ninja "${NINJA_JOBS[@]}" -C "$BUILD_DIR" image
    BUILD_RC=$?

    if [ $BUILD_RC -ne 0 ]; then
        echo "UEFI build failed!"
        echo "If a compiler was killed or no error is shown, memory may have run out: try --jobs 2."
        exit $BUILD_RC
    fi

    echo "UEFI build successful."

    # Build legacy BIOS image only as part of --all.
    if [ "$BUILD_ALL" -eq 1 ]; then
        echo "Building anyOS (legacy BIOS)..."
        ninja "${NINJA_JOBS[@]}" -C "$BUILD_DIR" bios-image
        BIOS_RC=$?

        if [ $BIOS_RC -ne 0 ]; then
            echo "Legacy BIOS build failed!"
            exit $BIOS_RC
        fi

        echo "Legacy BIOS build successful."
    fi

    # Build ISO image if requested
    if [ "$BUILD_ISO" -eq 1 ] || [ "$BUILD_ALL" -eq 1 ]; then
        echo "Building anyOS (ISO 9660, El Torito)..."
        ninja "${NINJA_JOBS[@]}" -C "$BUILD_DIR" iso
        ISO_RC=$?

        if [ $ISO_RC -ne 0 ]; then
            echo "ISO build failed!"
            exit $ISO_RC
        fi

        echo "ISO build successful: ${BUILD_DIR}/anyos.iso"
    fi
fi

# This part only warns when its sources cannot be downloaded.
if [ "$BASIC" -eq 0 ] && [ "$ANYOS_ARCH" = x86_64 ] && [ ! -e "$BUILD_DIR/amdgpu.stamp" ] &&
    ! grep -q '^ANYOS_AMDGPU:[^=]*=OFF' "$BUILD_DIR/CMakeCache.txt" && [[ "$MISSING_PARTS" != *AMD* ]]; then
    MISSING_PARTS="${MISSING_PARTS:+$MISSING_PARTS, }AMD's graphics driver (needs a network, the next build tries again)"
fi
[ -z "$MISSING_PARTS" ] || echo "Note: this system lacks: $MISSING_PARTS"
ELAPSED=$(( $(date +%s) - BUILD_START ))
printf "Build complete in %02d:%02d\n" $((ELAPSED / 60)) $((ELAPSED % 60))
