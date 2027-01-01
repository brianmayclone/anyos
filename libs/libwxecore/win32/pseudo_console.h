// SPDX-License-Identifier: MIT
// What pseudo_console.c and children.c share.
#pragma once
typedef struct WxePseudo WxePseudo; // behind an HPCON
// Passed with the spawn options so that a failed start leaves no state.
u32 wxe_pseudo_id(const WxePseudo *);
