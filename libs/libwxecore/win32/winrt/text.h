// SPDX-License-Identifier: MIT
// Strings of the Windows Runtime (HSTRING) for the classes in this folder.
#pragma once
#include "object.h"
const u16 *text_units(void *text, u32 *length);
u32 text_new(const u16 *units, u32 length, void **out);
u32 text_from_utf8(const char *bytes, u32 length, void **out);
u32 text_to_utf8(void *text, char **bytes, u32 *length); // malloc, with a zero
int text_is(const u16 *name, u32 length, const u16 *want);
