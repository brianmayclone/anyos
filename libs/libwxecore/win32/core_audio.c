// SPDX-License-Identifier: MIT
// Core Audio (WASAPI) for PE32 and PE32+ in shared mode: the device enumerator,
// one output and one microphone, IAudioClient and the services for rendering,
// recording, the clock and the volume. Sound goes through waveOut of winmm.dll,
// whose mixer is the only owner of the kernel queue. The microphone is in
// core_audio_capture.h, as is recording what all programs play (loopback).
// Exclusive mode is not available.
#include "dispatcher.h"
#include "divide64.h"
typedef uint8_t u8;
typedef uint64_t u64;
#define API __stdcall // of every method, too
DISPATCH_IMPORT void *calloc(size_t, size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT int API SetThreadPriority(uintptr_t, int);
DISPATCH_IMPORT uintptr_t API CreateThread(void *, size_t, u32(API *)(void *), void *, u32, u32 *);
DISPATCH_IMPORT int API SetEvent(uintptr_t);
DISPATCH_IMPORT uintptr_t API LoadLibraryW(const u16 *);
DISPATCH_IMPORT void *API GetProcAddress(uintptr_t, const char *);
DISPATCH_IMPORT int API QueryPerformanceCounter(int64_t *);
DISPATCH_IMPORT int API QueryPerformanceFrequency(int64_t *);
void *API CoTaskMemAlloc(size_t);

enum { POINTER = 0x80004003u, NO_INTERFACE = 0x80004002u, NO_AGGREGATION = 0x80040110u, OOM = 0x8007000eu,
       INVALID = 0x80070057u, UNSUPPORTED = 0x80004001u, NOT_FOUND = 0x80070490u, DENIED = 0x80070005u,
       NOT_INITIALIZED = 0x88890001u, ALREADY_INITIALIZED = 0x88890002u, NOT_STOPPED = 0x88890005u,
       TOO_LARGE = 0x88890006u, OUT_OF_ORDER = 0x88890007u, BAD_FORMAT = 0x88890008u, BAD_SIZE = 0x88890009u,
       NO_EXCLUSIVE = 0x8889000eu, EVENT_EXPECTED = 0x88890011u, NO_EVENT = 0x88890014u, CREATE_FAILED = 0x8889000au };
typedef struct { u32 a; u16 b, c; u8 d[8]; } Guid;
#define COM_ID(n) {n, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}
static const Guid unknown = COM_ID(0);
static const Guid enumerator_class = {0xbcde0395, 0xe52f, 0x467c, {0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e}};
static const Guid endpoint_id = {0x1be09788, 0x6894, 0x4089, {0x85, 0x86, 0x9a, 0x2a, 0x6c, 0x26, 0x5a, 0xc5}};
static int same(const Guid *a, const Guid *b) { return !__builtin_memcmp(a, b, sizeof *a); }

#pragma pack(push, 1)
typedef struct {
    u16 tag, channels;
    u32 rate, bytes;
    u16 align, bits, extra, valid;
    u32 mask;
    Guid kind;
} Format;
#pragma pack(pop)
enum { RATE = 48000, PCM = 1, FLOAT = 3, EXTENSIBLE = 0xfffe, PLAIN = 16, FULL = 40, BLOCK = 480, BLOCKS = 8,
       // Sound hardware takes up to 1024 frames at once. Two such pieces have to
       // wait in the kernel while the program still prepares the next period.
       SHORTEST = 3 * 1024 };
#define KIND(tag) {tag, 0, 0x10, {0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71}}
static const Format mix_format = {EXTENSIBLE, 2, RATE, RATE * 8, 8, 32, 22, 32, 3, KIND(FLOAT)};

// waveOut
typedef struct WaveHeader {
    void *data;
    u32 size, recorded;
    uintptr_t user;
    u32 flags, loops;
    struct WaveHeader *next;
    uintptr_t reserved;
} WaveHeader;
static struct {
    u32(API *count)(void);
    u32(API *open)(uintptr_t *, u32, const Format *, uintptr_t, uintptr_t, u32);
    u32(API *close)(uintptr_t);
    u32(API *reset)(uintptr_t);
    u32(API *prepare)(uintptr_t, WaveHeader *, u32);
    u32(API *write)(uintptr_t, WaveHeader *, u32);
} wave;
static int wave_ready(void) {
    static const char *const names[] = {"waveOutGetNumDevs", "waveOutOpen", "waveOutClose",
                                        "waveOutReset", "waveOutPrepareHeader", "waveOutWrite"};
    static int loaded;
    if (!__atomic_load_n(&loaded, __ATOMIC_ACQUIRE)) {
        uintptr_t dll = LoadLibraryW(L"winmm.dll");
        void *found[6];
        for (int i = 0; i < 6; ++i)
            if (!dll || !(found[i] = GetProcAddress(dll, names[i]))) return 0;
        __builtin_memcpy(&wave, found, sizeof wave);
        __atomic_store_n(&loaded, 1, __ATOMIC_RELEASE);
    }
    return wave.count() != 0;
}

enum Kind { FACTORY, ENUMERATOR, COLLECTION, DEVICE, STORE, CLIENT, RENDER, CLOCK, VOLUME, SESSION, CAPTURE, KINDS };
typedef struct Object Object;
typedef struct {
    WaveHeader header;
    int16_t samples[BLOCK * 2];
} Block;
typedef struct {
    u32 frames, flags;
    u64 position, when;
} Packet;
struct Object {
    const void *const *v;
    u32 refs, kind;
    Object *client;             // of a service
    const void *const *endpoint; // second interface of a device
    // An audio client. The lock covers everything below.
    int lock, initialized, running, worker;
    uintptr_t event, out;
    u32 flags, rate, channels, tag, bits, align;
    u32 capacity, read, queued, reserved; // ring of stereo frames
    u64 written;
    float volume;
    int mute;
    int16_t *ring;
    u8 *buffer;
    Block *blocks;
    u16 *text[2]; // of the session: display name and icon path
    Guid group;
    u32 flow; // of a device, its store and its client
    // Recording: packets of one period each, their sound is in `buffer`
    Packet *packet;
    u32 packet_limit, first, packets, remainder;
    int records, lost, heard;
    int64_t due; // time stamp of the next packet
};
static const void *const *const tables[KINDS];
static const Guid ids[KINDS] = {
    COM_ID(1),
    {0xa95664d2, 0x9614, 0x4f35, {0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6}},
    {0x0bd7a1be, 0x7a1a, 0x44db, {0x83, 0x97, 0xcc, 0x53, 0x92, 0x38, 0x7b, 0x5e}},
    {0xd666063f, 0x1587, 0x4e43, {0x81, 0xf1, 0xb9, 0x48, 0xe8, 0x07, 0x36, 0x3f}},
    {0x886d8eeb, 0x8cf2, 0x4446, {0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99}},
    {0x1cb9ad4c, 0xdbfa, 0x4c32, {0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2}},
    {0xf294acfc, 0x3146, 0x4483, {0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2}},
    {0xcd63314f, 0x3fba, 0x4a1b, {0x81, 0x2c, 0xef, 0x96, 0x35, 0x87, 0x28, 0xe7}},
    {0x87ce5498, 0x68d6, 0x44e5, {0x92, 0x15, 0x6d, 0xa4, 0x7e, 0xf8, 0x83, 0xd8}},
    {0xf4b1a599, 0x7266, 0x4319, {0xa8, 0xca, 0xe7, 0x0a, 0xcb, 0x11, 0xe8, 0xcd}},
    {0xc8adbd64, 0xe71e, 0x48a0, {0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17}},
};

static void enter(Object *o) {
    while (__atomic_exchange_n(&o->lock, 1, __ATOMIC_ACQUIRE)) Sleep(1);
}
static u32 leave(Object *o, u32 hr) {
    __atomic_store_n(&o->lock, 0, __ATOMIC_RELEASE);
    return hr;
}
static Object *make(u32 kind) {
    Object *o = calloc(1, sizeof *o);
    if (o) o->v = tables[kind], o->kind = kind, o->refs = 1;
    return o;
}
static u32 API retain(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static u32 API release(Object *o) {
    u32 left = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    if (o->client) release(o->client);
    if (o->out) {
        wave.reset(o->out);
        wave.close(o->out);
    }
    free(o->ring);
    free(o->buffer);
    free(o->blocks);
    free(o->packet);
    free(o->text[0]);
    free(o->text[1]);
    free(o);
    return 0;
}
static u32 API query(Object *o, const Guid *iid, void **out);
enum { RENDER_FLOW, CAPTURE_FLOW, ALL_FLOWS, ACTIVE = 1 };
#include "core_audio_capture.h"

// The class and the enumerator

static u32 API factory_create(Object *o, void *outer, const Guid *iid, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (outer) return NO_AGGREGATION;
    Object *made = make(ENUMERATOR);
    if (!made) return OOM;
    u32 hr = query(made, iid, out);
    release(made);
    return hr;
}
static u32 API factory_lock(Object *o, int lock) { return (void)o, (void)lock, 0; }
int wxe_audio_class(const void *id) { return same(id, &enumerator_class); }
u32 wxe_audio_factory(const void *iid, void **out) {
    Object *f = make(FACTORY);
    if (!f) return OOM;
    u32 hr = query(f, iid, out);
    release(f);
    return hr;
}

static const void *const endpoint_table[];
static u32 new_device(u32 flow, Object **out) {
    Object *d = make(DEVICE);
    if (d) d->endpoint = endpoint_table, d->flow = flow;
    *out = d;
    return d ? 0 : OOM;
}
static u32 API enum_endpoints(Object *o, u32 flow, u32 states, Object **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (flow > ALL_FLOWS || !states || states & ~15u) return INVALID;
    Object *c = make(COLLECTION);
    if (!c) return OOM;
    // The output comes first. `reserved` counts the microphones.
    c->queued = flow != CAPTURE_FLOW && (states & ACTIVE) && wave_ready();
    c->reserved = flow != RENDER_FLOW && (states & ACTIVE) && microphone_ready();
    *out = c;
    return 0;
}
static u32 API enum_default(Object *o, u32 flow, u32 role, Object **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (flow > CAPTURE_FLOW || role > 2) return INVALID;
    return (flow == RENDER_FLOW ? wave_ready() : microphone_ready()) ? new_device(flow, out) : NOT_FOUND;
}
static const u16 device_names[2][56] = {L"{0.0.0.00000000}.{8d4b2c10-3c57-4b0a-9d1e-616e794f5301}",
                                       L"{0.0.1.00000000}.{8d4b2c10-3c57-4b0a-9d1e-616e794f5302}"};
static u32 API enum_get(Object *o, const u16 *name, Object **out) {
    (void)o;
    if (!name || !out) return POINTER;
    *out = NULL;
    for (u32 flow = RENDER_FLOW; flow <= CAPTURE_FLOW; ++flow) {
        const u16 *own = device_names[flow];
        unsigned i = 0;
        while (name[i] && name[i] == own[i]) ++i;
        if (!name[i] && !own[i]) return enum_default(o, flow, 0, out);
    }
    return NOT_FOUND;
}
// The devices do not change, so nobody is ever notified.
static u32 API enum_notify(Object *o, void *client) { return (void)o, client ? 0 : POINTER; }

static u32 API collection_count(Object *o, u32 *out) {
    if (!out) return POINTER;
    *out = o->queued + o->reserved;
    return 0;
}
static u32 API collection_item(Object *o, u32 index, Object **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (index >= o->queued + o->reserved) return INVALID;
    return new_device(index < o->queued ? RENDER_FLOW : CAPTURE_FLOW, out);
}

// The device and its properties

static u32 copy(const void *data, size_t size, void **out) {
    if (!(*out = CoTaskMemAlloc(size))) return OOM;
    __builtin_memcpy(*out, data, size);
    return 0;
}
static u32 API device_activate(Object *o, const Guid *iid, u32 context, void *params, void **out) {
    (void)context, (void)params;
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, &ids[CLIENT])) return NO_INTERFACE;
    Object *c = make(CLIENT);
    if (!c) return OOM;
    c->volume = 1;
    c->flow = o->flow;
    *out = c;
    return 0;
}
static u32 API device_store(Object *o, u32 access, Object **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (access) return DENIED; // STGM_READ only
    if (!(*out = make(STORE))) return OOM;
    (*out)->flow = o->flow;
    return 0;
}
static u32 API device_id(Object *o, void **out) {
    return out ? copy(device_names[o->flow], sizeof device_names[0], out) : POINTER;
}
static u32 API device_state(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = ACTIVE;
    return 0;
}

static Object *owner(void *view) { return (Object *)((char *)view - offsetof(Object, endpoint)); }
static u32 API endpoint_query(void *view, const Guid *iid, void **out) { return query(owner(view), iid, out); }
static u32 API endpoint_retain(void *view) { return retain(owner(view)); }
static u32 API endpoint_release(void *view) { return release(owner(view)); }
static u32 API endpoint_flow(void *view, u32 *out) {
    if (!out) return POINTER;
    *out = owner(view)->flow;
    return 0;
}

typedef struct { Guid set; u32 id; } Key;
typedef struct {
    u16 type, reserved[3];
    union { u32 number; void *pointer; struct { u32 size; void *data; } blob; };
} Value;
enum { VT_UI4 = 19, VT_LPWSTR = 31, VT_BLOB = 65 };
#define DEVICE_SET {0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}
static const Key keys[] = {
    {DEVICE_SET, 14}, // friendly name
    {DEVICE_SET, 2},  // description
    {{0x026e516e, 0xb814, 0x414b, {0x83, 0xcd, 0x85, 0x6d, 0x6f, 0xef, 0x48, 0x22}}, 2}, // interface name
    {{0x1da5d803, 0xd492, 0x4edd, {0x8c, 0x23, 0xe0, 0xc0, 0xff, 0xee, 0x7f, 0x0e}}, 0}, // form factor
    {{0xf19f064d, 0x082c, 0x4e27, {0xbc, 0x73, 0x68, 0x82, 0xa1, 0xbb, 0x8e, 0x4c}}, 0}, // device format
};
enum { KEYS = sizeof keys / sizeof *keys };
static u32 API store_count(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = KEYS;
    return 0;
}
static u32 API store_at(Object *o, u32 index, Key *out) {
    (void)o;
    if (!out) return POINTER;
    if (index >= KEYS) return INVALID;
    *out = keys[index];
    return 0;
}
static u32 API store_get(Object *o, const Key *key, Value *out) {
    static const u16 names[2][17] = {L"anyOS Audio", L"anyOS Microphone"};
    const u16 *name = names[o->flow];
    if (!key || !out) return POINTER;
    *out = (Value){0};
    int i = 0;
    while (i < KEYS && (keys[i].id != key->id || !same(&keys[i].set, &key->set))) ++i;
    if (i == KEYS) return 0; // VT_EMPTY
    if (i == 3) {
        out->type = VT_UI4;
        out->number = o->flow == CAPTURE_FLOW ? 4 : 1; // Microphone, Speakers
        return 0;
    }
    void *data;
    u32 size = i == 4 ? sizeof mix_format : sizeof names[0], hr = copy(i == 4 ? (const void *)&mix_format : name, size, &data);
    if (hr) return hr;
    out->type = i == 4 ? VT_BLOB : VT_LPWSTR;
    if (i == 4) out->blob.size = size, out->blob.data = data;
    else out->pointer = data;
    return 0;
}
static u32 API store_set(Object *o, const Key *key, const Value *value) { return (void)o, (void)key, (void)value, DENIED; }
static u32 API store_commit(Object *o) { return (void)o, DENIED; }

// The client

static int16_t clip(float x) {
    x *= 32768;
    return x >= 32767 ? 32767 : x <= -32768 ? -32768 : x == x ? (int16_t)x : 0;
}
// 0 unless the format can be played. The rate may differ only on request.
static u32 sample_kind(const Format *f, int any_rate) {
    if (!f) return 0;
    u32 tag = f->tag;
    if (tag == EXTENSIBLE) {
        Guid kind = KIND(PCM);
        if (f->extra < 22) return 0;
        tag = f->kind.a;
        kind.a = tag;
        if (!same(&kind, &f->kind) || f->valid != f->bits) return 0;
    }
    if (!(tag == FLOAT && f->bits == 32) && !(tag == PCM && f->bits == 16)) return 0;
    if (f->channels < 1 || f->channels > 2 || f->align != f->channels * f->bits / 8 || f->bytes != f->rate * f->align)
        return 0;
    return f->rate == RATE || (any_rate && f->rate >= 8000 && f->rate <= RATE) ? tag : 0;
}

// Hand finished blocks out again and queue the next frames. Lock held.
static void feed(Object *o) {
    while (o->running && o->queued) {
        Block *b = NULL;
        for (int i = 0; i < BLOCKS && !b; ++i)
            if (!(__atomic_load_n(&o->blocks[i].header.flags, __ATOMIC_ACQUIRE) & 16)) b = &o->blocks[i];
        if (!b) return;
        u32 n = o->queued < BLOCK ? o->queued : BLOCK;
        float gain = o->mute ? 0 : o->volume;
        for (u32 i = 0; i < n * 2; ++i)
            b->samples[i] = (int16_t)(o->ring[(o->read * 2 + i) % (o->capacity * 2)] * gain);
        b->header.size = n * 4;
        if (wave.write(o->out, &b->header, sizeof b->header)) return;
        o->read = (o->read + n) % o->capacity;
        o->queued -= n;
    }
}
// Frames that the program has written and that were not played yet.
static u32 pending(Object *o) {
    u32 n = o->queued;
    for (int i = 0; i < BLOCKS; ++i)
        if (__atomic_load_n(&o->blocks[i].header.flags, __ATOMIC_ACQUIRE) & 16) n += o->blocks[i].header.size / 4;
    return n;
}
// One period after the other, also when the program delivers nothing.
static u32 API work(void *data) {
    Object *o = data;
    for (;;) {
        enter(o);
        if (!o->running) {
            o->worker = 0;
            leave(o, 0);
            release(o);
            return 0;
        }
        feed(o);
        uintptr_t event = o->event;
        int room = pending(o) < o->capacity;
        leave(o, 0);
        if (event && room) SetEvent(event);
        Sleep(10);
    }
}

enum { SHARED, LOOPBACK = 0x20000, WITH_EVENT = 0x40000, RATE_ADJUST = 0x100000,
       CONVERT = (int)0x80000000 };
static u32 API client_initialize(Object *o, u32 mode, u32 flags, int64_t length, int64_t period, const Format *f,
                             const Guid *session) {
    (void)period, (void)session;
    if (!f) return POINTER;
    if (mode > 1 || length < 0) return INVALID;
    if (mode != SHARED) return NO_EXCLUSIVE;
    int record = o->flow == CAPTURE_FLOW;
    if (flags & LOOPBACK && record) return 0x88890003u; // AUDCLNT_E_WRONG_ENDPOINT_TYPE
    u32 tag = sample_kind(f, (flags & ((u32)CONVERT | RATE_ADJUST)) != 0);
    if (!tag) return BAD_FORMAT;
    if (!(record ? microphone_ready() : wave_ready())) return CREATE_FAILED;
    record |= (flags & LOOPBACK) != 0;
    enter(o);
    if (o->initialized) return leave(o, ALREADY_INITIALIZED);
    if (length > 20000000) length = 20000000; // two seconds
    u64 wanted = (u64)length * f->rate;
    divide(&wanted, 10000000);
    u32 frames = (u32)wanted, least = SHORTEST;
    if (record) {
        u32 hr = capture_open(o, f, frames < least ? least : frames);
        if (hr) return leave(o, hr);
        goto opened;
    }
    o->capacity = frames < least ? least : frames;
    o->ring = calloc(o->capacity, 4);
    o->buffer = calloc(o->capacity, f->align);
    o->blocks = calloc(BLOCKS, sizeof *o->blocks);
    const Format plain = {.tag = PCM, .channels = 2, .rate = f->rate, .bytes = f->rate * 4, .align = 4, .bits = 16};
    u32 hr = !o->ring || !o->buffer || !o->blocks ? OOM : wave.open(&o->out, UINT32_MAX, &plain, 0, 0, 0) ? CREATE_FAILED : 0;
    if (hr) {
        free(o->ring), free(o->buffer), free(o->blocks);
        o->ring = NULL, o->buffer = NULL, o->blocks = NULL, o->out = 0;
        return leave(o, hr);
    }
    for (int i = 0; i < BLOCKS; ++i) {
        o->blocks[i].header.data = o->blocks[i].samples;
        o->blocks[i].header.size = sizeof o->blocks[i].samples;
        wave.prepare(o->out, &o->blocks[i].header, sizeof o->blocks[i].header);
    }
opened:
    o->flags = flags, o->rate = f->rate, o->channels = f->channels, o->tag = tag, o->align = f->align;
    o->records = record;
    o->initialized = 1;
    return leave(o, 0);
}
static u32 API client_size(Object *o, u32 *out) {
    if (!out) return POINTER;
    *out = o->capacity;
    return o->initialized ? 0 : NOT_INITIALIZED;
}
static u32 API client_latency(Object *o, int64_t *out) {
    if (!out) return POINTER;
    *out = BLOCKS * 100000;
    return o->initialized ? 0 : NOT_INITIALIZED;
}
static u32 API client_padding(Object *o, u32 *out) {
    if (!out) return POINTER;
    *out = 0;
    if (!o->initialized) return NOT_INITIALIZED;
    enter(o);
    *out = o->records ? capture_waiting(o) : pending(o);
    return leave(o, 0);
}
static u32 API client_mix(Object *o, void **out) {
    (void)o;
    return out ? copy(&mix_format, sizeof mix_format, out) : POINTER;
}
static u32 API client_supported(Object *o, u32 mode, const Format *f, void **closest) {
    if (closest) *closest = NULL;
    if (!f || (mode == SHARED && !closest)) return POINTER;
    if (mode > 1) return INVALID;
    if (mode != SHARED) return BAD_FORMAT;
    if (sample_kind(f, 0)) return 0;
    u32 hr = client_mix(o, closest);
    return hr ? hr : 1; // S_FALSE with the nearest format
}
static u32 API client_period(Object *o, int64_t *usual, int64_t *least) {
    (void)o;
    if (!usual && !least) return POINTER;
    if (usual) *usual = 100000;
    if (least) *least = 100000;
    return 0;
}
static u32 API client_start(Object *o) {
    if (!o->initialized) return NOT_INITIALIZED;
    enter(o);
    if (o->running) return leave(o, NOT_STOPPED);
    if ((o->flags & WITH_EVENT) && !o->event) return leave(o, NO_EVENT);
    o->running = 1;
    if (!o->worker) {
        retain(o);
        uintptr_t thread = CreateThread(NULL, 0, o->records ? capture_work : work, o, 0, NULL);
        if (!thread) {
            o->running = 0;
            leave(o, 0);
            release(o);
            return OOM;
        }
        o->worker = 1;
        SetThreadPriority(thread, 2); // THREAD_PRIORITY_HIGHEST
        dispatch_close(thread);
    }
    return leave(o, 0);
}
static u32 API client_stop(Object *o) {
    if (!o->initialized) return NOT_INITIALIZED;
    enter(o);
    int was = o->running;
    o->running = 0; // the few queued blocks still play
    return leave(o, was ? 0 : 1);
}
static u32 API client_reset(Object *o) {
    if (!o->initialized) return NOT_INITIALIZED;
    enter(o);
    if (o->running) return leave(o, NOT_STOPPED);
    if (o->reserved) return leave(o, 0x8889000bu); // AUDCLNT_E_BUFFER_OPERATION_PENDING
    if (o->out) wave.reset(o->out);
    o->queued = o->read = 0;
    o->first = o->packets = 0;
    o->written = 0;
    return leave(o, 0);
}
static u32 API client_event(Object *o, uintptr_t event) {
    if (!event) return INVALID;
    if (!o->initialized) return NOT_INITIALIZED;
    if (!(o->flags & WITH_EVENT)) return EVENT_EXPECTED;
    o->event = event;
    return 0;
}
static u32 API client_service(Object *o, const Guid *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!o->initialized) return NOT_INITIALIZED;
    for (u32 kind = RENDER; kind <= CAPTURE; ++kind) {
        if (!same(iid, &ids[kind])) continue;
        if (kind == (o->records ? RENDER : CAPTURE)) return 0x88890003u; // AUDCLNT_E_WRONG_ENDPOINT_TYPE
        Object *s = make(kind);
        if (!s) return OOM;
        retain(o);
        s->client = o;
        *out = s;
        return 0;
    }
    return NO_INTERFACE;
}

// The services

static u32 API render_get(Object *s, u32 frames, void **out) {
    Object *o = s->client;
    if (!out) return POINTER;
    *out = NULL;
    enter(o);
    if (o->reserved) return leave(o, OUT_OF_ORDER);
    if (frames > o->capacity - pending(o)) return leave(o, TOO_LARGE);
    o->reserved = frames;
    *out = o->buffer;
    return leave(o, 0);
}
static u32 API render_release(Object *s, u32 frames, u32 flags) {
    Object *o = s->client;
    if (flags & ~2u) return INVALID;
    enter(o);
    if (frames && !o->reserved) return leave(o, OUT_OF_ORDER);
    if (frames > o->reserved) return leave(o, BAD_SIZE);
    u32 at = (o->read + o->queued) % o->capacity;
    for (u32 i = 0; i < frames; ++i, at = at + 1 == o->capacity ? 0 : at + 1)
        for (u32 c = 0; c < 2; ++c) {
            u32 from = i * o->channels + (o->channels == 2 ? c : 0);
            o->ring[at * 2 + c] = flags & 2 ? 0 : o->tag == FLOAT ? clip(((const float *)o->buffer)[from])
                                                                 : ((const int16_t *)o->buffer)[from];
        }
    o->queued += frames;
    o->written += frames;
    o->reserved = 0;
    feed(o);
    return leave(o, 0);
}
static u32 API clock_frequency(Object *s, u64 *out) {
    if (!out) return POINTER;
    *out = s->client->rate;
    return 0;
}
static u32 API clock_position(Object *s, u64 *out, u64 *when) {
    Object *o = s->client;
    if (!out) return POINTER;
    enter(o);
    *out = o->written - (o->records ? 0 : pending(o));
    leave(o, 0);
    if (when) *when = (u64)time_100ns();
    return 0;
}
static u32 API clock_traits(Object *s, u32 *out) {
    (void)s;
    if (!out) return POINTER;
    *out = 1; // AUDIOCLOCK_CHARACTERISTIC_FIXED_FREQ
    return 0;
}
static u32 API volume_set(Object *s, float level, const Guid *context) {
    (void)context;
    if (!(level >= 0 && level <= 1)) return INVALID;
    s->client->volume = level;
    return 0;
}
static u32 API volume_get(Object *s, float *out) {
    if (!out) return POINTER;
    *out = s->client->volume;
    return 0;
}
static u32 API mute_set(Object *s, int mute, const Guid *context) {
    (void)context;
    s->client->mute = mute != 0;
    return 0;
}
static u32 API mute_get(Object *s, int *out) {
    if (!out) return POINTER;
    *out = s->client->mute;
    return 0;
}

// The session of a client: its state and what a mixer would show for it.
// Every client has a session of its own.
static u32 API session_state(Object *s, u32 *out) {
    if (!out) return POINTER;
    enter(s->client);
    *out = s->client->running != 0; // AudioSessionStateInactive, AudioSessionStateActive
    return leave(s->client, 0);
}
static u32 text_get(Object *o, int which, void **out) {
    if (!out) return POINTER;
    enter(o);
    static const u16 empty[1];
    const u16 *text = o->text[which] ? o->text[which] : empty;
    size_t n = 0;
    while (text[n++]);
    return leave(o, copy(text, n * sizeof *text, out));
}
static u32 text_set(Object *o, int which, const u16 *text) {
    if (!text) return POINTER;
    size_t n = 0;
    while (text[n++]);
    u16 *own = calloc(n, sizeof *own);
    if (!own) return OOM;
    __builtin_memcpy(own, text, n * sizeof *own);
    enter(o);
    u16 *old = o->text[which];
    o->text[which] = own;
    leave(o, 0);
    free(old);
    return 0;
}
static u32 API session_name(Object *s, void **out) { return text_get(s->client, 0, out); }
static u32 API session_set_name(Object *s, const u16 *text, const Guid *context) {
    (void)context;
    return text_set(s->client, 0, text);
}
static u32 API session_icon(Object *s, void **out) { return text_get(s->client, 1, out); }
static u32 API session_set_icon(Object *s, const u16 *text, const Guid *context) {
    (void)context;
    return text_set(s->client, 1, text);
}
static u32 API session_group(Object *s, Guid *out) {
    if (!out) return POINTER;
    enter(s->client);
    *out = s->client->group;
    return leave(s->client, 0);
}
static u32 API session_set_group(Object *s, const Guid *group, const Guid *context) {
    (void)context;
    if (!group) return POINTER;
    enter(s->client);
    s->client->group = *group;
    return leave(s->client, 0);
}
// Nobody outside the program changes or ends its session, so no event is due.
static u32 API session_notify(Object *s, void *events) {
    (void)s;
    return events ? 0 : POINTER;
}

#define COMMON query, retain, release
static const void *const factory_table[] = {COMMON, factory_create, factory_lock};
static const void *const enumerator_table[] = {COMMON, enum_endpoints, enum_default, enum_get, enum_notify, enum_notify};
static const void *const collection_table[] = {COMMON, collection_count, collection_item};
static const void *const device_table[] = {COMMON, device_activate, device_store, device_id, device_state};
static const void *const endpoint_table[] = {endpoint_query, endpoint_retain, endpoint_release, endpoint_flow};
static const void *const store_table[] = {COMMON, store_count, store_at, store_get, store_set, store_commit};
static const void *const client_table[] = {COMMON, client_initialize, client_size, client_latency, client_padding,
    client_supported, client_mix, client_period, client_start, client_stop, client_reset, client_event, client_service};
static const void *const render_table[] = {COMMON, render_get, render_release};
static const void *const capture_table[] = {COMMON, capture_get, capture_release, capture_next};
static const void *const clock_table[] = {COMMON, clock_frequency, clock_position, clock_traits};
static const void *const volume_table[] = {COMMON, volume_set, volume_get, mute_set, mute_get};
static const void *const session_table[] = {COMMON, session_state, session_name, session_set_name, session_icon,
    session_set_icon, session_group, session_set_group, session_notify, session_notify};
static const void *const *const tables[KINDS] = {factory_table, enumerator_table, collection_table, device_table,
    store_table, client_table, render_table, clock_table, volume_table, session_table, capture_table};

static u32 API query(Object *o, const Guid *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (same(iid, &unknown) || same(iid, &ids[o->kind])) *out = o;
    else if (o->kind == DEVICE && same(iid, &endpoint_id)) *out = &o->endpoint;
    else return NO_INTERFACE;
    retain(o);
    return 0;
}
