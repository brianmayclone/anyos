// SPDX-License-Identifier: MIT
#pragma once
#ifdef _M_IX86
#include "runtime.h"
#else
#include <stddef.h>
#include <stdint.h>
typedef uint32_t u32;
typedef uint16_t u16;
typedef uint8_t u8;
#endif

typedef struct Annotation Annotation;
// A successful lookup holds the window table lock. A zero generation
// requests the current lifetime, otherwise reject a recycled handle.
Annotation **wxe_acc_lock(u32 hwnd, u32 *generation);
void wxe_acc_unlock(void);
void wxe_acc_destroy(Annotation *);
u32 wxe_acc_factory(const u8 *iid, void **out);
