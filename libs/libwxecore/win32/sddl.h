// SPDX-License-Identifier: MIT
// Security descriptors and the names SDDL gives to their parts. Tables end
// with an empty name.
#pragma once
#include "dispatcher.h"
#ifdef _M_IX86
extern void *malloc(size_t);
extern void free(void *);
#define sddl_alloc malloc
#define sddl_free free
#else
typedef uint8_t u8;
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
#define sddl_alloc(n) HeapAlloc(GetProcessHeap(), 0, n)
#define sddl_free(p) HeapFree(GetProcessHeap(), 0, p)
#endif

typedef struct {
    u8 revision, count, authority[6];
    u32 rid[15];
} Sid;
typedef struct {
    const char name[3];
    u8 authority, count;
    u32 a, b;
} Alias;
typedef struct {
    const char name[3];
    u32 value;
} Mask;
typedef struct {
    u8 revision, reserved;
    u16 control;
    u32 owner, group, sacl, dacl;
} Descriptor;
typedef struct {
    u8 revision, reserved;
    u16 size, count, pad;
} Acl;
typedef struct {
    u8 type, flags;
    u16 size;
    u32 mask;
    Sid sid;
} Ace;
_Static_assert(sizeof(Descriptor) == 20 && sizeof(Acl) == 8 && offsetof(Ace, sid) == 8 &&
               offsetof(Sid, rid) == 8, "self-relative security descriptor ABI");

extern const Alias wxe_sddl_aliases[];
extern const Mask wxe_sddl_flags[], wxe_sddl_rights[], wxe_sddl_mandatory[];
