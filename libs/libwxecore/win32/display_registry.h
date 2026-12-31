// SPDX-License-Identifier: MIT
#pragma once
#include "dispatcher.h"
// Where a card is, and what it is
typedef struct { u32 place[3], vendor, device; } Card;
// Answers KMTQAITYPE_QUERYREGISTRY with an NTSTATUS.
u32 wxe_display_registry(const Card *card, void *data, u32 bytes);
