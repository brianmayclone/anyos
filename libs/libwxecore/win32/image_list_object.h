// SPDX-License-Identifier: MIT
// An HIMAGELIST is at the same time a pointer to its IImageList. icons.c
// keeps the lists, image_list_object.c has the methods of the object.
#pragma once
#include <stdint.h>

extern const uintptr_t wxe_image_list_methods[];
// Changes the number of references and returns the new one. A list begins
// with one and disappears with the last.
uint32_t wxe_image_list_refer(uintptr_t list, int change);
// An icon of a file in the given size, or 0 (icons.c).
uintptr_t wxe_file_icon(const uint16_t *name, int index, int width, int height);
