#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Include output.c through the model for its private monitor types.
dx=libs/libwxecore/d3d11
"${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror '-D__declspec(x)=' -I"$dx" \
    tests/graphics/wxe_card_model.c "$dx"/factory.c "$dx"/card.c "$dx"/driver_cards.c "$dx"/adapter.c "$dx"/object.c \
    libs/libwxecore/d3d9_card.c -o "$work/model"
"$work/model" no-card
"$work/model" no-card driver
"$work/model"
