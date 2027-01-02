// SPDX-License-Identifier: MIT
#pragma once
#include "dispatcher.h"
// Where a card is, and what it is
typedef struct { u32 place[3], vendor, device; } Card;
// Answers KMTQAITYPE_QUERYREGISTRY with an NTSTATUS.
u32 wxe_display_registry(const Card *card, void *data, u32 bytes);
// Answers the two questions for the libraries of a driver. `caller` is an address in
// the module that asks.
enum { LIBRARY_DIRECT3D = 1, LIBRARY_OPENGL = 2 }; // KMTQUERYADAPTERINFOTYPE
u32 wxe_display_library(const Card *card, u32 type, void *data, u32 bytes, const void *caller);
