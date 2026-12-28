// SPDX-License-Identifier: MIT
// What the units of HLINK.DLL share. All objects are PE32+ and live in the
// apartment that created them.
#pragma once
#include "calls64.h"
typedef struct { u32 a; u16 b, c; u8 d[8]; } Guid;
#define LINK_GUID(n) {0x79eac900 | (n), 0xbaf9, 0x11ce, {0x8c, 0x82, 0x00, 0xaa, 0x00, 0x4b, 0xa9, 0x0b}}
enum { LINK_FALSE = 1, LINK_NOT_DONE = 0x80004001u, LINK_NO_INTERFACE = 0x80004002u, LINK_POINTER = 0x80004003u,
       LINK_FAILED = 0x80004005u, LINK_NO_OUTER = 0x80040110u, LINK_READY = 0x800401f1u, LINK_DENIED = 0x80070005u,
       LINK_OOM = 0x8007000eu, LINK_BAD_ARG = 0x80070057u, LINK_BAD_DATA = 0x8007000du, LINK_UNKNOWN_PROTOCOL = 0x800c000du };
#define METHOD(object, index, ...) ((u32(*)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])
enum { MONIKER_EQUAL = 13, MONIKER_NAME = 20 }; // IMoniker

static inline int link_bad(u32 hr) { return hr >> 31; }
static inline int link_same(const void *a, const void *b) { return !__builtin_memcmp(a, b, 16); }
static inline void *link_hold(void *o) { return o ? METHOD(o, 1)(o), o : NULL; }
static inline void link_drop(void *o) { if (o) METHOD(o, 2)(o); }
static inline size_t link_length(const u16 *s) {
    size_t n = 0;
    while (s && s[n]) ++n;
    return n;
}
// Texts for the caller use CoTaskMemAlloc, which is malloc here. NULL stays
// NULL and is no error.
u16 *link_join(const u16 *a, u16 between, const u16 *b);
static inline u16 *link_copy(const u16 *s) { return s ? link_join(s, 0, NULL) : NULL; }
static inline u32 link_give(const u16 *s, u16 **out) { return (*out = link_copy(s)) || !s ? 0 : LINK_OOM; }
int link_begins(const u16 *text, const char *with); // without regard to case
int link_scheme(const u16 *text);                   // length of "http" in "http://…", 0 for a path
u32 link_name(void *moniker, u16 **out);
u32 link_moniker(const u16 *text, void **out);
u32 link_create(const u16 *target, const u16 *location, const u16 *friendly, void *site, u32 data, void *outer, const Guid *,
                void **out);
u32 link_open(const u16 *address); // with the program of the user for it
