// SPDX-License-Identifier: MIT
// Several shell items as one object.
#pragma once
#include <stdint.h>
// IShellItemArray with these IShellItems, which it keeps. An empty list is allowed.
uint32_t wxe_item_array(void *const *items, uint32_t count, const void *iid, void **out);
