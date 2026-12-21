#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Recover an incremental anyOS checkout after the ASL retirement.
set -euo pipefail

usage() {
    echo 'Usage: ./cleanup_repository.sh [--dry-run]'
    echo 'Stop active builds first. Moves stale ASL outputs to build/cleanup.XXXXXXXX.'
    echo 'Leaves sources, CMake configuration, VM images and user profiles in place.'
}
case "${1:-}" in
    --help|-h) usage; exit 0 ;;
    --dry-run|'') ;;
    *) usage >&2; exit 2 ;;
esac
if (( $# > 1 )); then usage >&2; exit 2; fi

cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")"
if [[ ! -f Cargo.toml || ! -f cmake/UserPrograms.cmake || ! -d kernel ||
      -L build || $(git rev-parse --show-toplevel) != "$PWD" ]]; then
    echo 'Expected an anyOS checkout and a non-symlink build directory.' >&2
    exit 1
fi

# Preflight the entire list before moving anything. Never follow links,
# including an intermediate sysroot or a local symlink to another checkout.
paths=()
queue_output() {
    local path=$1 component=$1 tracked
    while [[ $component != . ]]; do
        if [[ -L $component ]]; then
            echo "Refusing symbolic link: $component" >&2
            exit 1
        fi
        if [[ $component != */* ]]; then break; fi
        component=${component%/*}
    done
    [[ -e $path ]] || return 0
    tracked=$(git ls-files -- "$path")
    if [[ -n $tracked ]]; then
        echo "Refusing tracked path: $path" >&2
        exit 1
    fi
    paths+=("$path")
}

programs=(aslctl asld aslconsoled aslfsd aslnetd aslobsd)
for crate in apps/aslconsole apps/aslmanager apps/aslmanager/core "${programs[@]/#/bin/}" system/daemons/asl{d,consoled,fsd,netd,obsd}; do
    if [[ -e $crate/Cargo.toml || ( $crate == apps/aslmanager/core && -e apps/aslmanager/Cargo.toml ) ]]; then
        echo "Keeping local crate: $crate"
        continue
    fi
    queue_output "$crate/target"
    queue_output "$crate/Cargo.lock"
done
for name in "${programs[@]}"; do
    queue_output "build/sysroot/System/bin/$name"
done
queue_output 'build/sysroot/Applications/ASL Manager.app'
queue_output 'build/sysroot/Applications/ASL Console.app'
queue_output build/sysroot/System/etc/asl/toolchains
queue_output build/sysroot/System/etc/svc/asld
queue_output build/sysroot/System/var/asl/firmware/seabios.bin
queue_output build/sysroot/System/var/asl/firmware/vgabios-stdvga.bin

if (( ${#paths[@]} )); then
    queue_output build/sysroot/.stamp
    queue_output build/user-target/.workspace-stamp
    if [[ ${1:-} == --dry-run ]]; then
        printf 'Would archive: %s\n' "${paths[@]}"
        exit 0
    fi
    mkdir -p build
    backup=$(mktemp -d build/cleanup.XXXXXXXX)
    echo "Backup: $backup"
    for path in "${paths[@]}"; do
        mkdir -p "$backup/${path%/*}"
        mv -- "$path" "$backup/$path"
        echo "Archived: $path"
    done
else
    echo 'No stale ASL build outputs found.'
fi
echo 'Reconfigure and build with: cmake -S . -B build -G Ninja && ninja -C build'
