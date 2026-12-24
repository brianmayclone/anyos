// SPDX-License-Identifier: MIT
// IRecordInfo: how to create, copy and clear a structure of a type library.
#pragma once
#include "automation.h"

enum { VT_RECORD = 36 };
typedef struct RecordInfo RecordInfo;
struct RecordInfo {
    const struct {
        u32 (__stdcall *query)(RecordInfo *, const void *, void **);
        u32 (__stdcall *add)(RecordInfo *);
        u32 (__stdcall *release)(RecordInfo *);
        u32 (__stdcall *init)(RecordInfo *, void *);
        u32 (__stdcall *clear)(RecordInfo *, void *);
        u32 (__stdcall *copy)(RecordInfo *, const void *, void *);
        u32 (__stdcall *guid)(RecordInfo *, void *);
        u32 (__stdcall *name)(RecordInfo *, u16 **);
        u32 (__stdcall *size)(RecordInfo *, u32 *);
        u32 (__stdcall *type)(RecordInfo *, void **);
        u32 (__stdcall *get)(RecordInfo *, void *, const u16 *, Variant *);
        u32 (__stdcall *get_direct)(RecordInfo *, void *, const u16 *, Variant *, void **);
        u32 (__stdcall *put)(RecordInfo *, u32, void *, const u16 *, Variant *);
        u32 (__stdcall *put_direct)(RecordInfo *, u32, void *, const u16 *, Variant *);
        u32 (__stdcall *names)(RecordInfo *, u32 *, u16 **);
        int (__stdcall *matches)(RecordInfo *, RecordInfo *);
        void *(__stdcall *create)(RecordInfo *);
        u32 (__stdcall *create_copy)(RecordInfo *, const void *, void **);
        u32 (__stdcall *destroy)(RecordInfo *, void *);
    } *vt;
};
