// SPDX-License-Identifier: MIT
#pragma once
#include "adapter.h"

__declspec(dllexport) int WxeVulkanCard(void);
void card_use(int card);       // for the drivers that load from now on
void card_find(void);          // fills the list of adapters once
Object *card_adapter(void);
