// SPDX-License-Identifier: MIT
// What pseudo_console.c and children.c share.
#pragma once
typedef struct WxePseudo WxePseudo; // behind an HPCON
// The next child of this thread runs in this console. 0 for a wrong one.
int wxe_pseudo_next_child(const WxePseudo *);
