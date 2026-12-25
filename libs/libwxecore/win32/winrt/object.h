// SPDX-License-Identifier: MIT
// Objects of the Windows Runtime with several interfaces. Every interface is
// a face of one object: they share the reference count and the identity.
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef uint32_t u32;
typedef uint16_t u16;
typedef uint8_t u8;
typedef struct { u32 a; u16 b, c; u8 d[8]; } RtId;
typedef struct RtObject RtObject;
typedef struct { void *const *methods; RtObject *owner; } RtFace;
typedef struct { const RtId *id; void *const *methods; } RtInterface;
enum { RT_FACES = 4 };
typedef struct {
    const u16 *name;
    u32 size, count;
    RtInterface faces[RT_FACES];
    void (*drop)(RtObject *); // releases what the object holds, may be NULL
} RtClass;
struct RtObject {
    const RtClass *type;
    u32 refs;
    RtFace face[RT_FACES];
};
#define RT_POINTER 0x80004003u
#define RT_MEMORY 0x8007000eu
#define RT_INVALID 0x80070057u
#define RT_NO_INTERFACE 0x80004002u
#define RT_BOUNDS 0x8000000bu
#define RT_NOT_IMPLEMENTED 0x80004001u
#define RT_CLOSED 0x80000013u
#define RT_CHANGED 0x8000000cu
#define RT_CALL 0x8000000eu
#define RT_ABORTED 0x80004004u

// The first six entries of every method table.
u32 rt_query(RtFace *, const RtId *, void **);
u32 rt_retain(RtFace *);
u32 rt_release(RtFace *);
u32 rt_interfaces(RtFace *, u32 *, RtId **);
u32 rt_class_name(RtFace *, void **);
u32 rt_trust(RtFace *, u32 *);
#define RT_BASE (void *)rt_query, (void *)rt_retain, (void *)rt_release, \
                (void *)rt_interfaces, (void *)rt_class_name, (void *)rt_trust

// A new object with one reference and zeroed fields, or NULL.
RtObject *rt_new(const RtClass *);
int rt_same(const RtId *, const RtId *);
// Asks any COM object for an interface.
u32 rt_ask(void *object, const RtId *, void **out);
void rt_keep(void *object);
void rt_drop(void *object);
// Passes on face 0 of a new object and its reference.
u32 rt_give(RtObject *, void **out);
