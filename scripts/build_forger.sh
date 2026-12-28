#!/usr/bin/env bash
# Copyright (c) 2024-2026 Christian Moeller
#
# This project is open source and community-driven.
# Contributions are welcome! See README.md for details.
#
# SPDX-License-Identifier: MIT

# Builds only the game Forger, as a program for this Linux computer, and starts
# it. Neither anyOS nor a virtual machine is needed.
set -euo pipefail

usage() {
    cat <<'END'
Usage: scripts/build_forger.sh [--build-only] [--test-home] [--scenes] [options of the game]

Takes apps/forger and its libraries as they are in this folder, also changes
without a commit.

  --build-only  do not start the game
  --test-home   keep worlds and settings in build/forger-home, not in ~/.forger
  --scenes      with the scenes for pictures and tests, such as
                --showcase --volcano. The program is then forger-scenes

FORGER_DIR names the checkout of https://github.com/brianmayclone/forger that
connects the game to Linux. Default: the folder forger next to anyOS. It is
downloaded if it is missing.
END
}

start=1
test_home=0
scenes=()
while [ $# -gt 0 ]; do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        --build-only) start=0 ;;
        --test-home) test_home=1 ;;
        --scenes) scenes=(-- --cfg 'feature="scenes"') ;;
        --) shift; break ;;
        *) break ;;
    esac
    shift
done

anyos="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# In a worktree the folder next to the main checkout counts as well.
main="$(dirname "$(git -C "$anyos" rev-parse --path-format=absolute --git-common-dir)")"
forger="${FORGER_DIR:-$(dirname "$main")/forger}"

for tool in git python3 cargo cc pkg-config; do
    command -v "$tool" >/dev/null || { echo "Missing: $tool" >&2; exit 1; }
done
pkg-config --exists alsa || { echo "Missing: libasound2-dev (Fedora: alsa-lib-devel)" >&2; exit 1; }

if [ ! -e "$forger" ]; then
    git clone https://github.com/brianmayclone/forger.git "$forger"
fi
[ -f "$forger/tools/fetch_anyos.py" ] || { echo "$forger is no checkout of Forger" >&2; exit 1; }
cd "$forger"
unset RUSTUP_TOOLCHAIN   # the checkout names its own
mkdir -p target
exec 9>target/build_forger.lock
flock 9

# Cargo looks at times only. A file with other content but an older time, from
# another branch or worktree, would be missed: such files get the time of now.
sums=target/build_forger.sums
if [ -d anyos ]; then find anyos -type f -print0 | xargs -0 sha256sum > "$sums"; else : > "$sums"; fi
python3 tools/fetch_anyos.py --from "$anyos"
find anyos -type f -print0 | xargs -0 sha256sum | { grep -vxFf "$sums" || true; } | cut -c67- | tr '\n' '\0' | xargs -0r touch

# Painting the textures takes a while, so only if something of it changed.
stamp=target/build_forger.data
now="$(find tools/data.py anyos/tools/forger-textures anyos/libs/libforger anyos/sysroot/System/fonts \
    anyos/sysroot/System/translations anyos/apps/forger/src/logo.rs anyos/apps/forger/src/textures.rs \
    anyos/apps/forger/src/textures -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum)"
if [ ! -d data ] || [ "$now" != "$(cat "$stamp" 2>/dev/null)" ]; then
    rm -f "$stamp"
    python3 tools/data.py
    echo "$now" > "$stamp"
fi

# The flag reaches only the game itself, what it depends on stays as it is.
cargo rustc --release -p forger --bin forger "${scenes[@]}"
game="$forger/target/release/forger"
if [ ${#scenes[@]} -gt 0 ]; then
    # A name of its own, so that builds with and without scenes stay apart.
    cp "$game" "$game-scenes.new"
    mv "$game-scenes.new" "$game-scenes"
    game="$game-scenes"
fi
flock -u 9
exec 9>&-
echo "Forger: $game"
[ "$start" = 1 ] || exit 0

export FORGER_DATA="$forger/data"
if [ "$test_home" = 1 ]; then
    export XAUTHORITY="${XAUTHORITY:-$HOME/.Xauthority}"
    export HOME="$anyos/build/forger-home"
    mkdir -p "$HOME"
fi
exec "$game" "$@"
