// SPDX-License-Identifier: MIT
#pragma once
#include "runtime.h"

typedef struct Annotation Annotation;
// A successful lookup holds the window table lock. A zero generation
// requests the current lifetime, otherwise reject a recycled handle.
Annotation **wxe_acc_lock(u32 hwnd, u32 *generation);
void wxe_acc_unlock(void);
void wxe_acc_destroy(Annotation *);
u32 wxe_acc_factory(const u8 *iid, void **out);
