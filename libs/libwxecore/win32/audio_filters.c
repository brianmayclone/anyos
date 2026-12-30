// SPDX-License-Identifier: MIT
// PE32 DirectShow filters for sound files with their pins, see audio_filters.h: File Source (Async.),
// MPEG-1 Stream Splitter, Wave Parser, DMO Wrapper Filter with the MP3 decoder, Default DirectSound Device.
#include "audio_filters.h"

#define DS(a) {a, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}
static const u32 unknown_iid[4] = {0, 0, 0xc0, 0x46000000}, factory_iid[4] = {1, 0, 0xc0, 0x46000000};
static const u32 private_filter[4] = {0x6a1f0c52, 0x47e19b1d, 0x5e0b8fa4, 0x91c27d30};
static const u32 private_pin[4] = {0x6a1f0c53, 0x47e19b1d, 0x5e0b8fa4, 0x91c27d30};
static const u32 classes[KINDS][4] = {
    {0xe436ebb5, 0x11ce524f, 0x2000539f, 0x70a70baf}, {0x336475d0, 0x11ce942a, 0xaa0070a8, 0xb5ea2f00},
    {0xd51bd5a1, 0x11cf7548, 0x800020a5, 0x8af57ec7}, {0x94297043, 0x4dfdbd82, 0x7781deb0, 0x206d9c73},
    {0x79376820, 0x11cf07d0, 0x20004da2, 0x6797d7af},
};
static const char *const pin_names[KINDS][2] = {
    {0, "Output"}, {"Input", "Audio"}, {"input pin", "output"}, {"in0", "out0"}, {"Audio Input pin (rendered)", 0},
};
static void *const filter_vt[15], *const wrapper_vt[4], *const file_vt[5], *const pin_vt[18];

static int alike(const u16 *a, const char *b) {
    while (*b && *a == (u8)*b) ++a, ++b;
    return !*a && !*b;
}
static u32 retain(Filter *f) { return __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED); }
static u32 release(Filter *f) {
    u32 left = __atomic_sub_fetch(&f->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    free(f->path);
    free(f);
    return 0;
}
u32 filter_make(u32 kind, Filter **out) {
    Filter *f = malloc(sizeof *f);
    *out = f;
    if (!f) return OOM;
    __builtin_memset(f, 0, sizeof *f);
    f->vt = filter_vt, f->wrapper = wrapper_vt, f->file = file_vt;
    f->refs = 1, f->kind = kind, f->ready = kind != MEDIA_OBJECT;
    for (u32 i = 0; i < 2; ++i) f->pin[i] = (Pin){pin_vt, f, NULL};
    return 0;
}

// What passes through a pin. A decoder knows its output once its input is connected.
u32 pin_offers(const Pin *pin) {
    const Filter *f = pin->filter;
    if (pin != f->pin + OUT) return NOTHING;
    if (f->kind == SOURCE) return !f->path ? NOTHING : f->format.compressed ? MPEG_FILE : WAVE_FILE;
    if (!f->pin[IN].peer) return NOTHING;
    return f->kind == MPEG_SPLITTER ? MP3_FRAMES : f->kind == SOUND_OUTPUT ? NOTHING : SAMPLES;
}
u32 pin_takes(const Pin *pin) {
    static const u8 taken[KINDS] = {NOTHING, MPEG_FILE, WAVE_FILE, MP3_FRAMES, SAMPLES};
    return pin == pin->filter->pin + IN && pin->filter->ready ? taken[pin->filter->kind] : NOTHING;
}
static u32 carried(const Pin *pin) { return pin == pin->filter->pin + IN ? pin_takes(pin) : pin_offers(pin); }
u32 pin_join(Pin *out, Pin *in) {
    if (out != out->filter->pin + OUT || in != in->filter->pin + IN) return WRONG_DIRECTION;
    if (out->peer || in->peer) return ALREADY_CONNECTED;
    if (!pin_offers(out) || pin_offers(out) != pin_takes(in)) return NO_TYPES;
    out->peer = in, in->peer = out;
    retain(out->filter), retain(in->filter);
    in->filter->format = out->filter->format;
    return 0;
}
void pin_part(Pin *pin) {
    Pin *peer = pin->peer;
    if (!peer) return;
    pin->peer = peer->peer = NULL;
    release(pin->filter), release(peer->filter);
}

// Filters
static u32 find(Filter *f, const u32 *iid, void **out) {
    static const u32 persist[4] = {0x0000010c, 0, 0xc0, 0x46000000};
    static const u32 media[4] = DS(0x56a86899), base[4] = DS(0x56a86895), file[4] = DS(0x56a868a6);
    static const u32 wrapper[4] = {0x52d6f586, 0x48249f0f, 0x2ce3c88f, 0xc23049a0};
    if (!iid || !out) return POINTER;
    *out = same(iid, unknown_iid) || same(iid, persist) || same(iid, media) || same(iid, base) || same(iid, private_filter)
               ? (void *)f
           : f->kind == MEDIA_OBJECT && same(iid, wrapper) ? (void *)&f->wrapper
           : f->kind == SOURCE && same(iid, file)          ? (void *)&f->file
                                                           : NULL;
    return *out ? retain(f), 0 : NO_INTERFACE;
}
static u32 CALL filter_query(Filter *f, const u32 *iid, void **out) { return find(f, iid, out); }
static u32 CALL filter_retain(Filter *f) { return retain(f); }
static u32 CALL filter_release(Filter *f) { return release(f); }
static u32 CALL get_class(Filter *f, u32 *out) {
    if (!out) return POINTER;
    __builtin_memcpy(out, classes[f->kind], 16);
    return 0;
}
static u32 CALL stop(Filter *f) { return f->state = 0; }
static u32 CALL pause(Filter *f) { return f->state = 1, 0; }
static u32 CALL run(Filter *f, int64_t start) { return (void)start, f->state = 2, 0; }
static u32 CALL get_state(Filter *f, u32 wait, u32 *out) {
    (void)wait; // Transitions finish before the call returns.
    if (!out) return POINTER;
    *out = f->state;
    return 0;
}
static u32 CALL set_clock(Filter *f, void *clock) { return (void)f, (void)clock, 0; }
static u32 CALL get_clock(Filter *f, void **out) {
    (void)f;
    if (!out) return POINTER;
    *out = NULL;
    return 0;
}
static int has_pin(const Filter *f, u32 i) {
    return f->ready && pin_names[f->kind][i] && !(f->kind == MPEG_SPLITTER && i == OUT && !f->pin[IN].peer);
}
static u32 CALL enum_pins(Filter *f, void **out) {
    Object *pins[2];
    u32 n = 0;
    for (u32 i = 0; i < 2; ++i)
        if (has_pin(f, i)) pins[n++] = (Object *)(f->pin + i);
    return list_make(LIST_PINS, pins, n, out);
}
static u32 CALL find_pin(Filter *f, const u16 *name, void **out) {
    if (!name || !out) return POINTER;
    *out = NULL;
    for (u32 i = 0; i < 2; ++i)
        if (has_pin(f, i) && alike(name, pin_names[f->kind][i])) return retain(f), *out = f->pin + i, 0;
    return NOT_FOUND;
}
typedef struct {
    u16 name[128];
    Object *graph;
} FilterInfo;
static u32 CALL get_info(Filter *f, FilterInfo *out) {
    if (!out) return POINTER;
    __builtin_memcpy(out->name, f->name, sizeof f->name);
    if ((out->graph = f->graph)) M(out->graph, 1)(out->graph);
    return 0;
}
static u32 CALL join_graph(Filter *f, void *graph, const u16 *name) {
    u32 n = 0;
    for (; graph && name && name[n] && n < 127; ++n) f->name[n] = name[n];
    f->name[n] = 0;
    f->graph = graph;
    return 0;
}
static u32 CALL no_vendor(Filter *f, void **out) {
    (void)f;
    if (!out) return POINTER;
    *out = NULL;
    return UNSUPPORTED;
}
static void *const filter_vt[15] = {
    filter_query, filter_retain, filter_release, get_class, stop,     pause,      run,       get_state,
    set_clock,    get_clock,     enum_pins,      find_pin,  get_info, join_graph, no_vendor,
};

// IDMOWrapperFilter
static Filter *of_wrapper(void *face) { return (Filter *)((u8 *)face - offsetof(Filter, wrapper)); }
static u32 CALL wrapper_query(void *w, const u32 *iid, void **out) { return find(of_wrapper(w), iid, out); }
static u32 CALL wrapper_retain(void *w) { return retain(of_wrapper(w)); }
static u32 CALL wrapper_release(void *w) { return release(of_wrapper(w)); }
static u32 CALL wrapper_init(void *w, const u32 *object, const u32 *category) {
    static const u32 mp3_decoder[4] = {0xbbeea841, 0x4f520a63, 0xb3a9aba7, 0x8ad34ea8};
    if (!object || !category) return POINTER;
    if (!same(object, mp3_decoder)) return NOT_REGISTERED;
    if (of_wrapper(w)->ready) return UNEXPECTED;
    of_wrapper(w)->ready = 1;
    return 0;
}
static void *const wrapper_vt[4] = {wrapper_query, wrapper_retain, wrapper_release, wrapper_init};

// IFileSourceFilter
static Filter *of_file(void *face) { return (Filter *)((u8 *)face - offsetof(Filter, file)); }
static u32 CALL file_query(void *w, const u32 *iid, void **out) { return find(of_file(w), iid, out); }
static u32 CALL file_retain(void *w) { return retain(of_file(w)); }
static u32 CALL file_release(void *w) { return release(of_file(w)); }
static u16 *copy_path(const u16 *path) {
    u32 n = 0;
    while (path[n++]);
    u16 *copy = malloc(n * 2);
    if (copy) __builtin_memcpy(copy, path, n * 2);
    return copy;
}
static u32 CALL file_load(void *w, const u16 *path, const void *type) {
    Filter *f = of_file(w);
    (void)type;
    if (!path) return POINTER;
    if (f->path) return UNEXPECTED;
    u32 result = wxe_sound_file_format(path, &f->format);
    if (!result && !(f->path = copy_path(path))) result = OOM;
    return result;
}
static u32 CALL file_current(void *w, u16 **path, u32 *type) {
    Filter *f = of_file(w);
    if (!path) return POINTER;
    *path = NULL;
    if (type) __builtin_memset(type, 0, 72);
    if (!f->path) return 0;
    if (!(*path = copy_path(f->path))) return OOM;
    return type ? media_type_fill(f, pin_offers(f->pin + OUT), type) : 0;
}
static void *const file_vt[5] = {file_query, file_retain, file_release, file_load, file_current};

// IPin
static u32 CALL pin_query(Pin *p, const u32 *iid, void **out) {
    static const u32 pin_iid[4] = DS(0x56a86891);
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, unknown_iid) && !same(iid, pin_iid) && !same(iid, private_pin)) return NO_INTERFACE;
    retain(p->filter);
    *out = p;
    return 0;
}
static u32 CALL pin_retain(Pin *p) { return retain(p->filter); }
static u32 CALL pin_release(Pin *p) { return release(p->filter); }
static u32 CALL pin_connect(Pin *p, Object *to, const u32 *type) {
    if (!to) return POINTER;
    Pin *in = pin_of(to);
    if (!in || !media_type_fits(type, pin_offers(p))) return p->peer ? ALREADY_CONNECTED : NO_TYPES;
    return pin_join(p, in);
}
static u32 CALL pin_receive(Pin *p, Object *from, const u32 *type) {
    if (!from || !type) return POINTER;
    Pin *out = pin_of(from);
    return out ? pin_join(out, p) : NO_TYPES;
}
static u32 CALL pin_disconnect(Pin *p) {
    if (!p->peer) return 1;
    return pin_part(p), 0;
}
static u32 CALL pin_connected(Pin *p, void **out) {
    if (!out) return POINTER;
    *out = p->peer;
    return p->peer ? retain(p->peer->filter), 0 : NOT_CONNECTED;
}
static u32 CALL pin_type(Pin *p, u32 *type) {
    if (!type) return POINTER;
    __builtin_memset(type, 0, 72);
    return p->peer ? media_type_fill(p->filter, carried(p), type) : NOT_CONNECTED;
}
typedef struct {
    Filter *filter;
    u32 direction;
    u16 name[128];
} PinInfo;
static const char *pin_name(const Pin *p) { return pin_names[p->filter->kind][p - p->filter->pin]; }
static u32 CALL pin_info(Pin *p, PinInfo *out) {
    if (!out) return POINTER;
    __builtin_memset(out, 0, sizeof *out);
    retain(out->filter = p->filter);
    out->direction = (u32)(p - p->filter->pin);
    for (u32 i = 0; pin_name(p)[i]; ++i) out->name[i] = (u8)pin_name(p)[i];
    return 0;
}
static u32 CALL pin_direction(Pin *p, u32 *out) {
    if (!out) return POINTER;
    *out = (u32)(p - p->filter->pin);
    return 0;
}
static u32 CALL pin_id(Pin *p, u16 **out) {
    if (!out) return POINTER;
    u32 n = 0;
    while (pin_name(p)[n++]);
    if (!(*out = malloc(n * 2))) return OOM;
    for (u32 i = 0; i < n; ++i) (*out)[i] = (u8)pin_name(p)[i];
    return 0;
}
static u32 CALL pin_accepts(Pin *p, const u32 *type) { return !type ? POINTER : !media_type_fits(type, carried(p)); }
static u32 CALL pin_types(Pin *p, void **out) { return media_types(p->filter, pin_offers(p), out); }
static u32 CALL pin_inside(Pin *p, void **pins, u32 *count) {
    return (void)p, (void)pins, (void)count, UNSUPPORTED; // every input leads to every output
}
static u32 CALL pin_flow(Pin *p) { return p == p->filter->pin + OUT ? UNEXPECTED : 0; }
static u32 CALL pin_segment(Pin *p, int64_t start, int64_t end, double rate) {
    return (void)start, (void)end, (void)rate, pin_flow(p);
}
static void *const pin_vt[18] = {
    pin_query,    pin_retain, pin_release,   pin_connect, pin_receive, pin_disconnect, pin_connected, pin_type, pin_info,
    pin_direction, pin_id,    pin_accepts,   pin_types,   pin_inside,  pin_flow,       pin_flow,      pin_flow, pin_segment,
};

static void *own(Object *object, const u32 *iid) {
    void *found = NULL;
    if (!object || M(object, 0, const u32 *, void **)(object, iid, &found)) return NULL;
    M(object, 2)(object);
    return found;
}
Filter *filter_of(Object *object) { return own(object, private_filter); }
Pin *pin_of(Object *object) { return own(object, private_pin); }

// One stateless class factory for each kind
typedef struct {
    void *const *vt;
} Factory;
static void *const factory_vt[5];
static const Factory factories[KINDS] = {{factory_vt}, {factory_vt}, {factory_vt}, {factory_vt}, {factory_vt}};
static u32 CALL factory_ref(void *f) { return (void)f, 1; }
static u32 CALL factory_query(void *f, const u32 *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = same(iid, unknown_iid) || same(iid, factory_iid) ? f : NULL;
    return *out ? 0 : NO_INTERFACE;
}
static u32 CALL factory_create(const Factory *f, void *outer, const u32 *iid, void **out) {
    Filter *made;
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (outer) return 0x80040110; // CLASS_E_NOAGGREGATION
    if (filter_make((u32)(f - factories), &made)) return OOM;
    u32 result = find(made, iid, out);
    release(made);
    return result;
}
static u32 CALL factory_lock(void *f, int lock) { return (void)f, (void)lock, 0; }
static void *const factory_vt[5] = {factory_query, factory_ref, factory_ref, factory_create, factory_lock};

int wxe_sound_filter_class(const void *id) {
    for (u32 i = 0; i < KINDS; ++i)
        if (same(id, classes[i])) return 1;
    return 0;
}
u32 wxe_sound_filter_factory(const void *id, const void *iid, void **out) {
    u32 i = 0;
    while (i < KINDS - 1 && !same(id, classes[i])) ++i;
    return factory_query((void *)(factories + i), iid, out);
}
