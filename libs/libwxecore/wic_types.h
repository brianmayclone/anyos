// SPDX-License-Identifier: MIT
// What the units of the imaging component share.
#ifndef WXE_WIC_TYPES_H
#define WXE_WIC_TYPES_H
#include <stddef.h>
#include <stdint.h>

typedef uint32_t Hr;
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Guid;
typedef struct { int x, y, w, h; } Rect;
typedef struct { const void *const *v; unsigned refs; } Object;

// The PE32 units are built with -mrtd, so that all methods are __stdcall and
// remove their arguments. A method without an implementation must then know
// how many 32-bit words it receives, counting the object.
#ifdef _M_IX86
#define IMPORT extern
#define NATIVE __cdecl
#define WIC_EXPORT(name, bytes) __pragma(comment(linker, "/export:" #name "=_" #name "@" #bytes))
#else
#define IMPORT __declspec(dllimport)
#define NATIVE
#define WIC_EXPORT(name, bytes) __declspec(dllexport)
#endif
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT int HeapFree(uintptr_t, unsigned, void *);

enum {
    POINTER = 0x80004003u, INVALID = 0x80070057u, NO_INTERFACE = 0x80004002u,
    MEMORY = 0x8007000eu, FORMAT = 0x88982f80u, SMALL = 0x88982f8cu,
    LOCKED = 0x88982f0du, NOT_READY = 0x88982f0cu, WRONG_STATE = 0x88982f04u,
    NO_OPERATION = 0x88982f81u, NO_COMPONENT = 0x88982f50u, MAX_BYTES = 64 * 1024 * 1024
};
#define CALL(o,i,...) ((Hr (*)(Object *, __VA_ARGS__))(o)->v[i])

static inline int same(const Guid *a, const Guid *b) {
    for (unsigned i = 0; i < sizeof *a; ++i)
        if (((const uint8_t *)a)[i] != ((const uint8_t *)b)[i]) return 0;
    return 1;
}
static inline int wic_id(const Guid *id, unsigned type) {
    const Guid iid = {type,0xa8f2,0x4877,{0xba,0x0a,0xfd,0x2b,0x66,0x45,0xfb,0x94}};
    return same(id, &iid);
}
static inline void *create(const void *const *methods, size_t bytes) {
    Object *o = HeapAlloc(GetProcessHeap(), 8, bytes);
    if (o) { o->v = methods; o->refs = 1; }
    return o;
}
#endif
