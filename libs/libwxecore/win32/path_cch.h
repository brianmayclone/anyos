// SPDX-License-Identifier: MIT
#ifndef WXE_PATH_CCH_H
#define WXE_PATH_CCH_H
#include "dispatcher.h"

// find.c: resolves "." and ".." in `in`. `path` is room for `limit` units.
long wxe_canonical_path(u16 *out, size_t capacity, const u16 *in, u16 *path, size_t limit, int keep_dots);
#endif
