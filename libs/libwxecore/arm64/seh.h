// SPDX-License-Identifier: MIT
// Windows ARM64 user ABI. No host SDK types or native long widths.
#pragma once
typedef unsigned char U8;
typedef unsigned short U16;
typedef unsigned int U32;
typedef unsigned long long U64;
typedef struct {
    U32 flags, cpsr;
    U64 x[31], sp, pc;
    struct { U64 lo, hi; } v[32];
    U32 fpcr, fpsr;
    U8 debug[120];
} Context;
typedef struct Record {
    U32 code, flags;
    struct Record *next;
    void *address;
    U32 count, pad;
    U64 info[15];
} Record;
typedef struct { U32 begin, data; } Function;
typedef struct { U64 low, high; } Bounds;
typedef struct { U64 *x[12], *d[8]; } Pointers;
typedef struct { U64 frame; U32 handler; const U8 *data; U32 flags; } Unwind;
_Static_assert(sizeof(Context) == 0x390 && __builtin_offsetof(Context, v) == 0x110, "CONTEXT");
_Static_assert(sizeof(Record) == 0x98 && __builtin_offsetof(Record, info) == 32, "EXCEPTION_RECORD64");
_Static_assert(sizeof(Function) == 8, "ARM64 RUNTIME_FUNCTION");

int wxe_unwind(const U8 *image, U32 size, U32 pc, const Function *fn,
               Context *ctx, Bounds stack, Pointers *ptrs, Unwind *out);
U32 wxe_length(const U8 *image, U32 size, const Function *fn);

typedef struct { U64 base; U32 size; Function *table; U32 count; } Image;
typedef struct { Image image; Function *fn; Unwind result; } Frame;
int wxe_span(const Image *, U64 address, U64 length, int execute);
int wxe_executable(U64 pc);
int wxe_step(U64 pc, Context *ctx, Frame *frame, Pointers *ptrs);
Bounds wxe_stack(void);
int wxe_image(U64 pc, Image *img);
int wxe_data_image(U64 data, Image *img);
int wxe_readable(U64 at, U64 bytes);
