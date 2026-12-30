// SPDX-License-Identifier: MIT
// The parts of a DirectShow graph for sound files: source, splitter, decoder and sound output.
// They describe the way of the sound and check that it fits. No samples pass through their pins:
// the graph (quartz.c) finds the file at the start of a complete chain and plays it on its own.
#pragma once
#include "runtime.h"

void *malloc(size_t);
void free(void *);

#define CALL __stdcall
#define POINTER 0x80004003u
#define BAD 0x80070057u
#define OOM 0x8007000eu
#define UNSUPPORTED 0x80004001u
#define NO_INTERFACE 0x80004002u
#define ABORTED 0x80004004u
#define FAILED 0x80004005u
#define UNEXPECTED 0x8000ffffu
#define NOT_REGISTERED 0x80040154u
#define ALREADY_CONNECTED 0x80040204u
#define NO_TYPES 0x80040207u
#define WRONG_DIRECTION 0x80040208u
#define NOT_CONNECTED 0x80040209u
#define NO_FILE_LOADED 0x8004020cu
#define NOT_FOUND 0x80040216u
#define CANNOT_CONNECT 0x80040217u
#define CANNOT_RENDER 0x80040218u
#define NO_FILE 0x80070002u

typedef struct {
    void **vt;
} Object;
#define M(o, n, ...) ((u32(CALL *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
static inline int same(const u32 *a, const u32 *b) { return !__builtin_memcmp(a, b, 16); }

typedef struct {
    u32 rate, channels, bits, compressed;
} SoundFormat;
// What a pin carries. The first two are the bytes of a file.
enum { NOTHING, MPEG_FILE, WAVE_FILE, MP3_FRAMES, SAMPLES };
enum { SOURCE, MPEG_SPLITTER, WAVE_PARSER, MEDIA_OBJECT, SOUND_OUTPUT, KINDS };
enum { MAX_FILTERS = 16, IN = 0, OUT = 1 };

typedef struct Filter Filter;
typedef struct Pin Pin;
struct Pin {
    void *const *vt;
    Filter *filter;
    Pin *peer; // Both ends hold a reference to the other filter.
};
struct Filter {
    void *const *vt, *const *wrapper, *const *file;
    u32 refs, kind, state, ready;
    void *graph; // The graph owns the filter, so this is no reference.
    Pin pin[2];
    SoundFormat format; // valid from the file or from the connected input
    u16 name[128], *path;
};
u32 filter_make(u32 kind, Filter **out);
Filter *filter_of(Object *object); // NULL for filters and pins of others, without a reference
Pin *pin_of(Object *object);
u32 pin_offers(const Pin *pin), pin_takes(const Pin *pin);
u32 pin_join(Pin *out, Pin *in);
void pin_part(Pin *pin);
enum { LIST_PINS, LIST_FILTERS, LIST_TYPES };
u32 list_make(u32 kind, Object *const *items, u32 count, void **out);
u32 media_types(const Filter *filter, u32 carried, void **out);
int media_type_fits(const u32 *type, u32 carried);
u32 media_type_fill(const Filter *filter, u32 carried, u32 *type);

// The filters of one graph
typedef struct {
    Filter *filter[MAX_FILTERS];
    u32 count;
} Chain;
u32 chain_add(Chain *c, void *graph, Filter *f, const u16 *name);
u32 chain_remove(Chain *c, Filter *f);
// What one call has joined and added, to take it back when a later step fails
typedef struct {
    Pin *joined[KINDS];
    u32 count, added;
} Steps;
u32 chain_join(Pin *out, Pin *in, Steps *steps);
u32 chain_connect(Chain *c, void *graph, Pin *out, Pin *in, Steps *steps); // in is NULL to end in the sound output
void chain_undo(Chain *c, Steps *steps);
const u16 *chain_file(const Chain *c);

u32 wxe_sound_file_format(const u16 *path, SoundFormat *out);
