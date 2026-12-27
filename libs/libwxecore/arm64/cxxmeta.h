// SPDX-License-Identifier: MIT
// Native ARM64 C++ exception metadata. All addresses below are image RVAs.
// Signed frame displacements are applied by the caller after stack checks.
#pragma once
#include "seh.h"

typedef struct {
    U32 states, tries, flags;  // 1 synchronous, 4 noexcept
    U32 is_catch, info, begin;
    int state, floor, parent;
    Image image;
    U32 version, cleanup, try_map;
} CxxMeta;

typedef struct {
    int low, high, catch_high;
    U32 count, handlers;
} CxxTry;

typedef struct {
    U32 flags, type;
    int dest;
    U32 handler;
    int parent;
    U32 count, continuation[2];
} CxxCatch;

typedef struct {
    int next;
    U32 action, kind; // none, direct destructor, indirect destructor, funclet
    int object;
} CxxStep;

// Version 3 or 4. Pass the adjusted control PC (subtract 4 for a return).
int cxx_open(CxxMeta *m, const Image *img, U32 version, const U8 *handler_data, U32 begin, U32 pc);
int cxx_try(const CxxMeta *m, U32 index, CxxTry *t);
int cxx_catch(const CxxMeta *m, const CxxTry *t, U32 index, CxxCatch *c);
int cxx_step(const CxxMeta *m, int state, CxxStep *s);
