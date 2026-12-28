// SPDX-License-Identifier: MIT
// The window that a file dialog belongs to, see dialog_owner.c.
#pragma once
#include <stdint.h>
typedef struct {
    uintptr_t helper, locked;
} DialogOwner;
// A top-level window of the calling thread that can own a dialog, or 0 if the
// desktop finds one itself. Always followed by wxe_dialog_owner_done.
uintptr_t wxe_dialog_owner(uintptr_t owner, DialogOwner *);
void wxe_dialog_owner_done(const DialogOwner *);
