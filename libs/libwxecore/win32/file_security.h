// SPDX-License-Identifier: MIT
// Security descriptors of files, made from the owner, group and mode.
#pragma once
#include <stdint.h>
enum { FILE_DESCRIPTOR_MAX = 20 + 2 * 16 + 8 + 6 * 24 };
// Fills a self-relative descriptor and returns its length, or 0 and an error.
uint32_t wxe_file_descriptor(const uint16_t *path, uint32_t info, uint32_t *out, uint32_t *status);
