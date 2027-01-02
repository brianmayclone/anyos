// SPDX-License-Identifier: MIT
#pragma once
#include "adapter.h"

enum { DRIVER_CARDS = 8 };
// Cards with a Windows driver of their own, for the graphics service only. Returns how many.
unsigned driver_cards(AdapterDesc *out);
