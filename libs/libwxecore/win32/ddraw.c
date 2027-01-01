// SPDX-License-Identifier: MIT
// PE32 DirectDraw. A single software adapter shares its surface budget
// across objects. Versions 1, 2 and 4 describe the display and its memory,
// only version 7 has surfaces. No exclusive display switching or hardware acceleration.
#include "runtime.h"

void *malloc(size_t);
void free(void *);
int wxe_own_window(u32);
int __stdcall GetSystemMetrics(int);
int __stdcall GlobalMemoryStatusEx(void *);

#define CALL __stdcall
#define BAD 0x80070057u
#define UNSUPPORTED 0x80004001u
#define NO_INTERFACE 0x80004002u
#define DDERR(n) (0x88760000u + (n))
enum {
    OFFSCREEN = 0x40,
    PRIMARY = 0x200,
    SYSTEM = 0x800,
    TEXTURE = 0x1000,
    DEVICE3D = 0x2000,
    VIDEO = 0x4000,
    LOCAL = 0x10000000,
    NONLOCAL = 0x20000000,
    // Limit this process's DirectDraw pool to one maximum-size XRGB
    // canvas, as defined by WXE's DIB and D3D9 software surface limits.
    POOL_BYTES = 16777216 * 4
};
static u32 allocated;
static void *const draw_vt[30], *const surface_vt[49];
static void *const draw1_vt[23], *const draw2_vt[24], *const draw4_vt[28];
typedef struct {
    void *const *vt;
    u32 refs;
} Object;
typedef struct {
    Object base;
    u32 normal;
} Draw;
typedef struct {
    Object base;
    Draw *parent;
    u32 width, height, bytes, caps, locked;
    u32 pixels[];
} Surface;
static const u32 draw_iid[] = {0x15e65ec0, 0x11d23b9c, 0x60002fb9, 0x5bea9797};
static const u32 surface_iid[] = {0x06675a80, 0x11d23b9b, 0x60002fb9, 0x5bea9797};
static const u32 draw1_iid[] = {0x6c14db80, 0x11cea733, 0x200021a5, 0x60e50baf};
static const u32 draw2_iid[] = {0xb3a6f3e0, 0x11cf2b43, 0xaa00dea2, 0x5633b900};
static const u32 draw4_iid[] = {0x9c59509a, 0x11d139bd, 0xc0004a8c, 0xc530d94f};
static const struct {
    const u32 *iid;
    void *const *vt;
} versions[] = {{draw_iid, draw_vt}, {draw1_iid, draw1_vt}, {draw2_iid, draw2_vt}, {draw4_iid, draw4_vt}};
enum { VERSIONS = sizeof versions / sizeof *versions };
static const u32 unknown_iid[] = {0, 0, 0xc0, 0x46000000};
static const char adapter[] = "WXE software rasterizer";
// The only adapter by its own name. NULL stands for the same one.
static const u32 adapter_guid[] = {0x57584501, 0x4d4f4e49, 0x544f5231, 0x44524157};
static const u32 xrgb[] = {32, 0x40, 0, 32, 0xff0000, 0xff00, 0xff, 0};

static u32 CALL retain(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static u32 CALL release(Object *o) {
    u32 left = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) {
        if (o->vt == surface_vt) {
            Surface *s = (Surface *)o;
            __atomic_sub_fetch(&allocated, s->bytes, __ATOMIC_RELAXED);
            release(&s->parent->base);
        }
        free(o);
    }
    return left;
}
static u32 CALL query(Object *o, const u32 *iid, Object **out) {
    if (!out || !iid)
        return 0x80004003;
    *out = NULL;
    if (!__builtin_memcmp(iid, unknown_iid, 16) ||
        (o->vt == surface_vt && !__builtin_memcmp(iid, surface_iid, 16))) {
        *out = o;
        retain(o);
        return 0;
    }
    if (o->vt == surface_vt)
        return NO_INTERFACE;
    for (u32 i = 0; i < VERSIONS; ++i) {
        if (__builtin_memcmp(iid, versions[i].iid, 16))
            continue;
        if (o->vt == versions[i].vt) {
            *out = o;
            retain(o);
            return 0;
        }
        // Another version of the interface is an object of its own. Both
        // describe the same adapter.
        Draw *d = malloc(sizeof *d);
        if (!d)
            return 0x8007000e;
        *d = (Draw){{versions[i].vt, 1}, ((Draw *)o)->normal};
        *out = &d->base;
        return 0;
    }
    return NO_INTERFACE;
}
typedef int(CALL *EnumAdapter)(const u32 *, char *, char *, void *, u32);
u32 WIN(DirectDrawEnumerateExA, 12)
    DirectDrawEnumerateExA(EnumAdapter callback, void *context, u32 flags) {
    if (!callback || flags & ~7u)
        return BAD;
    char description[sizeof adapter], name[] = "\\\\.\\DISPLAY1";
    __builtin_memcpy(description, adapter, sizeof adapter);
    // The primary display comes without a monitor. A program that looks for the
    // adapter of a monitor copies the GUID that belongs to it.
    char primary[sizeof adapter], display[] = "display";
    __builtin_memcpy(primary, adapter, sizeof adapter);
    if (callback(NULL, primary, display, context, 0) && flags & 1) { // DDENUM_ATTACHEDSECONDARYDEVICES
        u32 guid[4];
        __builtin_memcpy(guid, adapter_guid, sizeof guid);
        callback(guid, description, name, context, 1);
    }
    return 0;
}
typedef int(CALL *EnumOld)(const u32 *, char *, char *, void *);
u32 WIN(DirectDrawEnumerateA, 8) DirectDrawEnumerateA(EnumOld callback, void *context) {
    if (!callback)
        return BAD;
    char description[sizeof adapter], name[] = "display";
    __builtin_memcpy(description, adapter, sizeof adapter);
    callback(NULL, description, name, context);
    return 0;
}
static u32 create(const u32 *guid, Draw **out, void *const *vt, void *outer) {
    if (!out)
        return BAD;
    *out = NULL;
    if (outer)
        return 0x80040110;
    if (U(guid) == 1)
        return DDERR(563); // DDCREATE_HARDWAREONLY
    if (guid && U(guid) != 2 && __builtin_memcmp(guid, adapter_guid, 16))
        return DDERR(561);
    Draw *d = malloc(sizeof *d);
    if (!d)
        return 0x8007000e;
    *d = (Draw){{vt, 1}, 0};
    *out = d;
    return 0;
}
u32 WIN(DirectDrawCreateEx, 16)
    DirectDrawCreateEx(const u32 *guid, Draw **out, const u32 *iid, void *outer) {
    if (out)
        *out = NULL;
    if (!iid || __builtin_memcmp(iid, draw_iid, 16))
        return BAD;
    return create(guid, out, draw_vt, outer);
}
u32 WIN(DirectDrawCreate, 12) DirectDrawCreate(const u32 *guid, Draw **out, void *outer) {
    return create(guid, out, draw1_vt, outer);
}
static u32 CALL cooperative(Draw *d, u32 window, u32 flags) {
    if (flags != 8)
        return UNSUPPORTED; // DDSCL_NORMAL
    if (window && !wxe_own_window(window))
        return BAD;
    d->normal = 1;
    return 0;
}
static u32 CALL test_level(Draw *d) { return d->normal ? 0 : DDERR(212); }
static u32 CALL identifier(Draw *d, char *id, u32 flags) {
    if (!id || flags > 1)
        return BAD;
    // DDDEVICEIDENTIFIER2 ends at byte 1068, followed by ABI padding. The
    // structure of version 4 has no certification level at the end.
    __builtin_memset(id, 0, d->base.vt == draw4_vt ? 1064 : 1068);
    __builtin_memcpy(id, "ddraw.dll", 10);
    __builtin_memcpy(id + 512, adapter, sizeof adapter);
    return 0;
}
static void describe(u32 *out, u32 w, u32 h, u32 caps) {
    __builtin_memset(out, 0, 124);
    out[0] = 124;
    out[1] = 0x100e | !!caps;
    out[2] = h;
    out[3] = w;
    out[4] = w * 4;
    __builtin_memcpy(out + 18, xrgb, sizeof xrgb);
    out[26] = caps;
}
// Bytes of DDSURFACEDESC and, from version 4 on, DDSURFACEDESC2. The older one
// is the beginning of the newer one.
static u32 description_size(const Draw *d) {
    return d->base.vt == draw1_vt || d->base.vt == draw2_vt ? 108 : 124;
}
static u32 CALL display(Draw *d, u32 *out) {
    const u32 bytes = description_size(d);
    if (!out || *out != bytes)
        return BAD;
    int w = GetSystemMetrics(0), h = GetSystemMetrics(1);
    if (w <= 0 || h <= 0)
        return UNSUPPORTED;
    u32 full[31];
    describe(full, w, h, 0);
    full[0] = bytes;
    __builtin_memcpy(out, full, bytes);
    return 0;
}
typedef int(CALL *EnumMode)(u32 *, void *);
static u32 CALL modes(Draw *d, u32 flags, const u32 *filter, void *context, EnumMode cb) {
    if (!cb || flags & ~3u || (filter && (filter[0] != description_size(d) || filter[1] & ~0x41006u)))
        return BAD;
    u32 mode[31] = {description_size(d)};
    u32 hr = display(d, mode);
    if (hr)
        return hr;
    if (filter) {
        u32 f = filter[1];
        if (((f & 2) && mode[2] != filter[2]) || ((f & 4) && mode[3] != filter[3]) ||
            ((f & 0x40000) && filter[6]) ||
            ((f & 0x1000) && (filter[18] != 32 || filter[19] != 0x40 || filter[21] != 32)))
            return 0;
    }
    cb(mode, context);
    return 0;
}
static u32 budget(u32 *total, u32 *available) {
    // MEMORYSTATUSEX. Both system RAM and the PE32 process address space
    // constrain the software pool. Allocations consume actual process RAM.
    uint64_t status[8] = {64};
    if (!GlobalMemoryStatusEx(status))
        return DDERR(380);
    uint64_t limit = status[1] < status[5] ? status[1] : status[5];
    *total = limit < POOL_BYTES ? (u32)limit : POOL_BYTES;
    u32 used = __atomic_load_n(&allocated, __ATOMIC_RELAXED);
    *available = used < *total ? *total - used : 0;
    if (status[2] < *available)
        *available = (u32)status[2];
    if (status[6] < *available)
        *available = (u32)status[6];
    return 0;
}
static u32 CALL memory(Draw *d, const u32 *caps, u32 *total, u32 *available) {
    (void)d;
    if (!caps || (!total && !available))
        return BAD;
    u32 flags = caps[0];
    if (caps[1] || caps[2] || caps[3] ||
        flags & ~(OFFSCREEN | PRIMARY | SYSTEM | TEXTURE | DEVICE3D | VIDEO | LOCAL | NONLOCAL) ||
        ((flags & SYSTEM) && (flags & (VIDEO | LOCAL | NONLOCAL))) ||
        ((flags & LOCAL) && (flags & NONLOCAL)))
        return DDERR(100);
    u32 size = 0, left = 0;
    // Only plain offscreen buffers can be allocated from this pool.
    if (!(flags & (PRIMARY | TEXTURE | DEVICE3D | NONLOCAL))) {
        u32 hr = budget(&size, &left);
        if (hr)
            return hr;
    }
    if (total)
        *total = size;
    if (available)
        *available = left;
    return 0;
}
// DDSCAPS of version 2 is one word.
static u32 CALL memory2(Draw *d, const u32 *caps, u32 *total, u32 *available) {
    const u32 all[4] = {caps ? *caps : 0};
    return memory(d, caps ? all : NULL, total, available);
}
// DDCAPS grew at its end with DirectX 5 and 6.
enum { CAPS3 = 316, CAPS5 = 364 };
static int caps_size(u32 bytes) { return bytes == CAPS3 || bytes == CAPS5 || bytes == 380; }
static u32 CALL capabilities(Draw *d, u32 *hardware, u32 *software) {
    (void)d;
    if ((!hardware && !software) || (hardware && !caps_size(*hardware)) ||
        (software && !caps_size(*software)))
        return BAD;
    u32 size, left;
    u32 hr = budget(&size, &left);
    if (hr)
        return hr;
    if (hardware) {
        const u32 bytes = *hardware;
        __builtin_memset(hardware, 0, bytes);
        hardware[0] = bytes;
        hardware[1] = 0x02000000; // DDCAPS_NOHARDWARE
    }
    if (software) {
        const u32 bytes = *software;
        __builtin_memset(software, 0, bytes);
        software[0] = bytes;
        software[15] = size;
        software[16] = left;
        software[33] = OFFSCREEN | SYSTEM | VIDEO | LOCAL;
        if (bytes == 380)
            software[91] = software[33];
    }
    return 0;
}
static u32 CALL create_surface(Draw *d, const u32 *desc, Surface **out, void *outer) {
    if (!out)
        return BAD;
    *out = NULL;
    if (outer)
        return 0x80040110;
    if (!d->normal)
        return DDERR(212);
    if (!desc || desc[0] != 124 || (desc[1] & ~0x1000u) != 7)
        return BAD;
    if ((desc[1] & 0x1000) && __builtin_memcmp(desc + 18, xrgb, sizeof xrgb))
        return DDERR(145);
    u32 w = desc[3], h = desc[2], flags = desc[26];
    if (!w || !h || w > 8192 || h > 8192)
        return BAD;
    if (!(flags & OFFSCREEN) || flags & ~(OFFSCREEN | SYSTEM | VIDEO | LOCAL) ||
        (flags & SYSTEM && flags & (VIDEO | LOCAL)) || desc[27] || desc[28] || desc[29])
        return DDERR(100);
    u32 bytes = w * h * 4;
    u32 size, left;
    if (budget(&size, &left) || bytes > left)
        return DDERR(380);
    u32 used = __atomic_load_n(&allocated, __ATOMIC_RELAXED);
    do {
        if (used > size - bytes)
            return DDERR(380);
    } while (!__atomic_compare_exchange_n(&allocated, &used, used + bytes, 0, __ATOMIC_RELAXED,
                                          __ATOMIC_RELAXED));
    Surface *s = malloc(sizeof *s + bytes);
    if (!s) {
        __atomic_sub_fetch(&allocated, bytes, __ATOMIC_RELAXED);
        return DDERR(380);
    }
    retain(&d->base);
    s->base = (Object){surface_vt, 1};
    s->parent = d;
    s->width = w;
    s->height = h;
    s->bytes = bytes;
    s->caps = OFFSCREEN | (flags & SYSTEM ? SYSTEM : VIDEO | LOCAL);
    s->locked = 0;
    __builtin_memset(s->pixels, 0, bytes);
    *out = s;
    return 0;
}
static u32 CALL surface_desc(Surface *s, u32 *out) {
    if (!out || *out != 124)
        return BAD;
    describe(out, s->width, s->height, s->caps);
    return 0;
}
static u32 CALL surface_caps(Surface *s, u32 *out) {
    if (!out)
        return BAD;
    out[0] = s->caps;
    out[1] = out[2] = out[3] = 0;
    return 0;
}
static u32 CALL pixel_format(Surface *s, u32 *out) {
    (void)s;
    if (!out || *out != 32)
        return BAD;
    __builtin_memcpy(out, xrgb, sizeof xrgb);
    return 0;
}
static u32 CALL lock(Surface *s, const u32 *rect, u32 *out, u32 flags, u32 event) {
    if (event || flags & ~0x831u || (flags & 0x30) == 0x30 || !out || *out != 124)
        return BAD;
    if (rect)
        return UNSUPPORTED;
    if (__atomic_exchange_n(&s->locked, 1, __ATOMIC_ACQUIRE))
        return DDERR(430);
    describe(out, s->width, s->height, s->caps);
    out[1] |= 0x800;
    out[9] = U(s->pixels);
    return 0;
}
static u32 CALL unlock(Surface *s, const u32 *rect) {
    if (rect)
        return BAD;
    return __atomic_exchange_n(&s->locked, 0, __ATOMIC_RELEASE) ? 0 : DDERR(584);
}
static u32 CALL get_draw(Surface *s, Draw **out) {
    if (!out)
        return BAD;
    *out = s->parent;
    retain(&s->parent->base);
    return 0;
}
static u32 CALL is_lost(Surface *s) {
    (void)s;
    return 0;
}

// Keep PE32 stack cleanup exact even for unsupported calls.
#define ARG u32 __attribute__((unused))
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wc2x-extensions"
static u32 CALL no1(ARG) { return UNSUPPORTED; }
static u32 CALL no2(ARG, ARG) { return UNSUPPORTED; }
static u32 CALL no3(ARG, ARG, ARG) { return UNSUPPORTED; }
static u32 CALL no4(ARG, ARG, ARG, ARG) { return UNSUPPORTED; }
static u32 CALL no5(ARG, ARG, ARG, ARG, ARG) { return UNSUPPORTED; }
static u32 CALL no6(ARG, ARG, ARG, ARG, ARG, ARG) { return UNSUPPORTED; }
#pragma clang diagnostic pop
#undef ARG
// clang-format off
static void *const draw_vt[30]={
    /*  0 */ query, retain, release, no1, no4, no5, create_surface, no3, modes, no5,
    /* 10 */ no1, capabilities, display, no3, no2, no2, no2, no2, no2, no1,
    /* 20 */ cooperative, no6, no3, memory, no3, no1, test_level, identifier, no4, no3
};
static void *const draw1_vt[23]={
    /*  0 */ query, retain, release, no1, no4, no5, no4, no3, modes, no5,
    /* 10 */ no1, capabilities, display, no3, no2, no2, no2, no2, no2, no1,
    /* 20 */ cooperative, no4, no3
};
static void *const draw2_vt[24]={
    /*  0 */ query, retain, release, no1, no4, no5, no4, no3, modes, no5,
    /* 10 */ no1, capabilities, display, no3, no2, no2, no2, no2, no2, no1,
    /* 20 */ cooperative, no6, no3, memory2
};
static void *const draw4_vt[28]={
    /*  0 */ query, retain, release, no1, no4, no5, no4, no3, modes, no5,
    /* 10 */ no1, capabilities, display, no3, no2, no2, no2, no2, no2, no1,
    /* 20 */ cooperative, no6, no3, memory, no3, no1, test_level, identifier
};
static void *const surface_vt[49]={
    /*  0 */ query, retain, release, no2, no2, no6, no4, no6, no3, no3,
    /* 10 */ no4, no3, no3, no2, surface_caps, no2, no3, no2, no2, no3,
    /* 20 */ no2, pixel_format, surface_desc, no3, is_lost, lock, no2, no1, no2, no3,
    /* 30 */ no3, no2, unlock, no6, no2, no3, get_draw, no2, no2, no3,
    /* 40 */ no5, no4, no2, no2, no1, no2, no2, no2, no2
};
// clang-format on
