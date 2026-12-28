// SPDX-License-Identifier: MIT
// Shared parts of the Text Services Framework (msctf.dll): thread manager and
// documents (text_services.c), contexts (text_context.c), compartments
// (text_compartment.c) and languages (text_profiles.c).
#pragma once
#include "dispatcher.h"

enum { TEXT_FALSE = 1, TEXT_INVALID = 0x80070057u, TEXT_NO_INTERFACE = 0x80004002u, TEXT_NOT_THERE = 0x80004001u,
       TEXT_FAILED = 0x80004005u, TEXT_UNEXPECTED = 0x8000ffffu, TEXT_NO_MEMORY = 0x8007000eu,
       TEXT_NO_AGGREGATION = 0x80040110u, TEXT_NO_CONNECTION = 0x80040200u, TEXT_CONNECTIONS_FULL = 0x80040201u };
typedef struct { u32 a; u16 b, c; unsigned char d[8]; } Guid;
#define TF_ID(n) {n, 0x2021, 0x11d2, {0x93, 0xe0, 0, 0x60, 0xb0, 0x67, 0xb8, 0x6e}}
static const Guid text_unknown_id = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    text_source_id = {0x4ea48a35, 0x60ae, 0x446f, {0x8f, 0xd6, 0xe6, 0xa8, 0xd8, 0x24, 0x59, 0xf7}},
    text_compartments_id = {0x7dcf57ac, 0x18ad, 0x438b, {0x82, 0x4d, 0x97, 0x9b, 0xff, 0xb7, 0x4b, 0x7c}};
static inline int text_same(const void *a, const Guid *b) { return !__builtin_memcmp(a, b, sizeof *b); }
static inline u32 text_hold(void *o) { return (*(u32(__stdcall ***)(void *))o)[1](o); }
static inline u32 text_drop(void *o) { return (*(u32(__stdcall ***)(void *))o)[2](o); }
static inline u32 text_ask(void *o, const Guid *id, void **out) {
    return (*(u32(__stdcall ***)(void *, const Guid *, void **))o)[0](o, id, out);
}

// Sinks that a program registers with ITfSource. The owner keeps its own lock.
enum { TEXT_SINKS = 8 };
typedef struct TextValue TextValue;
typedef struct { TextValue *sink[TEXT_SINKS]; u32 cookie[TEXT_SINKS]; } TextSinks;
u32 text_sink_add(TextSinks *, const Guid *iid, void *object, u32 *cookie);
u32 text_sink_remove(TextSinks *, u32 cookie);
u32 text_sinks_copy(TextSinks *, void *out[TEXT_SINKS]); // with a reference each
void text_sinks_clear(TextSinks *);

// ITfCompartmentMgr as a part of another object, whose references it uses.
// Without an owner it lives as long as the program.
typedef struct Cell Cell;
typedef struct { const void *const *v; void *owner; Cell *cells; } Compartments;
void text_compartments_begin(Compartments *, void *owner);
void text_compartments_end(Compartments *);

// Enumerations of objects (IEnumTf...) with the given interface.
u32 text_list(const Guid *iid, void *const *items, u32 count, u32 at, void **out);

typedef struct Document Document;
typedef struct Context Context;
u32 text_context_make(Document *, u32 client, void *store, Context **out, u32 *cookie);
Context *text_context(void *);                       // the object, or NULL when it is not one of ours
Document *text_context_document(Context *);          // without a reference
void text_context_pushed(Context *, int pushed);     // the document holds it, not the other way round

u32 text_profiles(const Guid *iid, void **out);
