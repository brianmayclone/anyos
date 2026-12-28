// SPDX-License-Identifier: MIT
// Splits an address into its parts, without memory of its own. uri_parts.c
#pragma once
#include <stddef.h>
#include <stdint.h>
#include "uri.h"
typedef struct { uint32_t at, n; int there; } UriPart;
typedef struct { UriPart text[URI_TEXTS]; uint32_t scheme, port, host_type; int has_port; } UriParts;
// Whether two of the Uri_CREATE flags contradict each other.
int wxe_uri_conflict(uint32_t flags);
// The most units that wxe_uri_split writes for a text of `n` units.
size_t wxe_uri_room(size_t n);
// 0 for a text that is no address.
int wxe_uri_split(const uint16_t *text, uint32_t n, uint32_t flags, UriParts *out, uint16_t *store, uint32_t room);
