// SPDX-License-Identifier: MIT
// Common declarations of the PE32+ units with small functions of system
// libraries. What anyOS has no counterpart for fails with a documented error,
// because an import without a function would return zero, which looks like
// success.
#pragma once
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
typedef uint8_t u8;
typedef uintptr_t Handle;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { int x, y; } Point;
typedef struct { const uintptr_t *vt; } Object;
void *malloc(size_t);
void free(void *);
int fail_with(u32 error); // sets the last error and returns 0
int IsWindow(Handle);
void *GlobalAlloc(u32, size_t);
void *GlobalLock(void *);
int GlobalUnlock(void *);
DISPATCH_IMPORT u32 GetSysColor(int);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
