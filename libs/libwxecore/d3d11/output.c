// SPDX-License-Identifier: MIT
// The one monitor of anyOS as IDXGIOutput6. Its modes are those of
// EnumDisplaySettings. Reading the screen is not offered here: only programs
// that ask the user get pictures of it.
#include "output.h"
#include "cpu_surface.h"
#include "device.h"
#include "swap_fullscreen.h"

__declspec(dllimport) int QueryPerformanceCounter(uint64_t *);
__declspec(dllimport) int QueryPerformanceFrequency(uint64_t *);
__declspec(dllimport) void Sleep(unsigned);

typedef struct { int left, top, right, bottom; } Area;
typedef struct { unsigned size; Area monitor, work; unsigned flags; uint16_t device[32]; } Monitor;
typedef struct { uint16_t name[32]; Area place; int attached; unsigned rotation; uintptr_t monitor; } OutputDesc;
typedef struct { OutputDesc desc; unsigned bits, space; float red[2], green[2], blue[2], white[2], darkest, brightest, brightest_full; } OutputDesc1;
typedef struct { ModeDesc mode; int stereo; } ModeDesc1;
// DEVMODEW up to the frequency.
typedef struct {
    uint16_t device[32], version, driver, size, extra;
    unsigned fields, unused[23], bits, width, height, flags, frequency;
} Mode;
_Static_assert(sizeof(OutputDesc) == 96 && offsetof(OutputDesc1, bits) == 96, "DXGI_OUTPUT_DESC");
_Static_assert(offsetof(Mode, width) == 172 && sizeof(Mode) == 188, "DEVMODEW");

int EnumDisplaySettingsW(const uint16_t *, unsigned, Mode *);
uintptr_t MonitorFromWindow(uintptr_t, unsigned);
int GetMonitorInfoW(uintptr_t, Monitor *);

enum { MORE_DATA = 0x887a0003, CURRENT_MODE = 0xffffffff, PROGRESSIVE = 1, UPRIGHT = 1 };

typedef struct { Object base; DxBackend *adapter; } Output;

static const Guid ids[] = {
    {0xae02eedb,0xc735,0x4690,{0x8d,0x52,0x5a,0x8d,0xc2,0x02,0x13,0xaa}}, // IDXGIOutput
    {0x00cddea8,0x939b,0x4b83,{0xa3,0x40,0xa6,0x85,0x22,0x66,0x66,0xcc}}, // 1
    {0x595e39d1,0x2724,0x4663,{0x99,0xb1,0xda,0x96,0x9d,0xe2,0x83,0x64}}, // 2
    {0x8a6bb301,0x7e7e,0x41f4,{0xa8,0xe0,0x5b,0x32,0xf7,0xf9,0x9b,0x18}}, // 3
    {0xdc7dca35,0x2196,0x414d,{0x9f,0x53,0x61,0x78,0x84,0x03,0x2a,0x60}}, // 4
    {0x80a07424,0xab52,0x42eb,{0x83,0x3c,0x0c,0x42,0xfd,0x28,0x2d,0x98}}, // 5
    {0x068346e8,0xaaec,0x4b84,{0xad,0xd7,0x13,0x7f,0x51,0x3f,0x77,0xa1}}, // 6
};
static Hr output_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    int known = guid_equal(iid, &iid_unknown) || guid_equal(iid, &iid_dxgi_object);
    for (unsigned i = 0; !known && i < sizeof ids / sizeof *ids; ++i) known = guid_equal(iid, &ids[i]);
    if (!known) return NO_INTERFACE;
    com_retain(o);
    *out = o;
    return 0;
}
static unsigned output_release(Object *o) {
    unsigned n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        dx_adapter_release(&((Output *)o)->adapter->adapter);
        HeapFree(GetProcessHeap(), 0, o);
    }
    return n;
}
static Hr output_parent(Output *o, const Guid *iid, void **out) {
    return dx_adapter_query(&o->adapter->adapter, iid, out);
}
static Hr output_desc(Object *o, OutputDesc *out) {
    (void)o;
    if (!out) return INVALID_CALL;
    Monitor m = {.size = sizeof m};
    uintptr_t monitor = MonitorFromWindow(0, 1); // the primary one
    if (!GetMonitorInfoW(monitor, &m)) return INVALID_CALL;
    *out = (OutputDesc){.place = m.monitor, .attached = 1, .rotation = UPRIGHT, .monitor = monitor};
    __builtin_memcpy(out->name, m.device, sizeof out->name);
    return 0;
}
// Colors and brightness of an ordinary sRGB monitor.
static Hr output_desc1(Object *o, OutputDesc1 *out) {
    OutputDesc desc;
    if (!out || output_desc(o, &desc)) return INVALID_CALL;
    *out = (OutputDesc1){.desc = desc, .bits = 8, .red = {.64f, .33f}, .green = {.3f, .6f}, .blue = {.15f, .06f},
                         .white = {.3127f, .329f}, .darkest = .5f, .brightest = 270, .brightest_full = 270};
    return 0;
}

static int mode_at(unsigned index, unsigned format, ModeDesc1 *out) {
    Mode mode = {.size = sizeof mode};
    if (!EnumDisplaySettingsW(NULL, index, &mode)) return 0;
    *out = (ModeDesc1){{mode.width, mode.height, mode.frequency, 1, format, PROGRESSIVE, 0}, 0};
    return 1;
}
// A format that no swap chain can have has no modes either.
static Hr list_modes(unsigned format, unsigned *count, void *list, size_t bytes) {
    if (!count) return INVALID_CALL;
    unsigned room = *count, n = 0;
    ModeDesc1 mode;
    while (dx_color_format(format) && mode_at(n, format, &mode)) {
        if (list && n < room) __builtin_memcpy((char *)list + n * bytes, &mode, bytes);
        ++n;
    }
    *count = list && n > room ? room : n;
    return list && n > room ? MORE_DATA : 0;
}
static Hr output_modes(Object *o, unsigned format, unsigned flags, unsigned *count, ModeDesc *list) {
    (void)o; (void)flags;
    return list_modes(format, count, list, sizeof *list);
}
static Hr output_modes1(Object *o, unsigned format, unsigned flags, unsigned *count, ModeDesc1 *list) {
    (void)o; (void)flags;
    return list_modes(format, count, list, sizeof *list);
}
// Without a size the closest mode is that of the desktop.
static Hr closest(const ModeDesc *want, ModeDesc1 *best, Object *device) {
    unsigned format = want->format ? want->format : DX_RGBA8;
    if (!want->width != !want->height || (!want->format && !device)) return INVALID_CALL;
    if (!dx_color_format(format)) return NOT_FOUND;
    if (!want->width) return mode_at(CURRENT_MODE, format, best) ? 0 : NOT_FOUND;
    uint64_t least = ~0ull;
    ModeDesc1 mode;
    for (unsigned i = 0; mode_at(i, format, &mode); ++i) {
        int64_t w = (int64_t)mode.mode.width - want->width, h = (int64_t)mode.mode.height - want->height;
        uint64_t away = (uint64_t)(w < 0 ? -w : w) + (uint64_t)(h < 0 ? -h : h);
        if (away >= least) continue;
        least = away;
        *best = mode;
    }
    return least == ~0ull ? NOT_FOUND : 0;
}
static Hr output_closest(Object *o, const ModeDesc *want, ModeDesc *out, Object *device) {
    (void)o;
    ModeDesc1 best;
    if (!want || !out) return INVALID_CALL;
    Hr hr = closest(want, &best, device);
    if (!hr) *out = best.mode;
    return hr;
}
static Hr output_closest1(Object *o, const ModeDesc1 *want, ModeDesc1 *out, Object *device) {
    (void)o;
    ModeDesc1 best;
    if (!want || !out) return INVALID_CALL;
    Hr hr = closest(&want->mode, &best, device);
    if (!hr) *out = best;
    return hr;
}

// Programs time their frames with this. The clock of the monitor is not known
// here, so the beat has its rate, and all threads wake on the same one.
static Hr output_wait(Object *o) {
    (void)o;
    uint64_t now, second;
    ModeDesc1 mode;
    unsigned rate = mode_at(CURRENT_MODE, DX_RGBA8, &mode) && mode.mode.numerator ? mode.mode.numerator : 60;
    QueryPerformanceFrequency(&second);
    QueryPerformanceCounter(&now);
    uint64_t left = second / rate - now % (second / rate);
    Sleep((unsigned)((left * 1000 + second - 1) / second));
    return 0;
}
static Hr output_own(Object *o, Object *device, int exclusive) {
    (void)o; (void)exclusive;
    return device ? 0 : INVALID_CALL;
}
static void output_disown(Object *o) { (void)o; }
static Hr output_none(Object *o) { (void)o; return UNSUPPORTED; }
static Hr output_duplicate(Object *o, Object *device, void **out) {
    (void)o; (void)device;
    if (out) *out = NULL;
    return UNSUPPORTED;
}
static Hr output_duplicate1(Object *o, Object *device, unsigned flags, unsigned count, const unsigned *formats, void **out) {
    (void)flags; (void)count; (void)formats;
    return output_duplicate(o, device, out);
}
static int output_no_overlays(Object *o) { (void)o; return 0; }
static Hr output_overlay(Object *o, unsigned format, Object *device, unsigned *flags) {
    (void)o; (void)format;
    if (!device || !flags) return INVALID_CALL;
    *flags = 0;
    return 0;
}
static Hr output_overlay_color(Object *o, unsigned format, unsigned space, Object *device, unsigned *flags) {
    (void)space;
    return output_overlay(o, format, device, flags);
}
static Hr output_composition(Object *o, unsigned *flags) {
    (void)o;
    if (!flags) return INVALID_CALL;
    *flags = 0;
    return 0;
}
static const void *const output_methods[] = {
    output_query, com_retain, output_release, com_set_data, com_set_interface, com_get_data, output_parent,
    output_desc, output_modes, output_closest, output_wait, output_own, output_disown,
    output_none, output_none, output_none, // gamma
    output_none, output_none, output_none, // display surface, statistics
    output_modes1, output_closest1, output_none, output_duplicate,
    output_no_overlays, output_overlay, output_overlay_color, output_duplicate1,
    output_desc1, output_composition
};
Hr dx_output_of(DxBackend *backend, unsigned index, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    AdapterDesc1 desc;
    dx_adapter_desc1(backend, &desc);
    if (index || desc.desc.luid != wxe_display_luid()) return NOT_FOUND;
    Output *o = HeapAlloc(GetProcessHeap(), 8, sizeof *o);
    if (!o) return NO_MEMORY;
    o->base = (Object){output_methods, 1};
    o->adapter = backend;
    dx_adapter_retain(&backend->adapter);
    *out = o;
    return 0;
}
Hr dx_output(void **out) {
    // A renderer fallback changes the device, not the owner of the monitor.
    DxBackend *backend = dx_first_venus();
    if (!backend) backend = &dx_backends[d3d_gpu_available() ? 1 : 0];
    return dx_output_of(backend, 0, out);
}
