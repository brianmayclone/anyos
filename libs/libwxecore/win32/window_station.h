// SPDX-License-Identifier: MIT
// What the access lists of window stations and desktops need from their owner.
#pragma once
#include <stdint.h>
enum { SE_WINDOW_OBJECT = 7 };
// Copies the access list of a window station or desktop. Returns its size, 0
// for an object without a list of its own, -1 for an unknown handle.
int wxe_window_object_list(uintptr_t object, void *out, uint32_t capacity);
// Replaces the list, NULL removes it. Returns a Windows error.
uint32_t wxe_window_object_restrict(uintptr_t object, const void *list, uint32_t bytes);
// The integrity label as an access list with one entry. The getter returns 0
// for an object without one, and -1 for an unknown handle.
enum { WINDOW_LABEL = 28 };
int wxe_window_object_label(uintptr_t object, void *out);
uint32_t wxe_window_object_set_label(uintptr_t object, const void *list);
