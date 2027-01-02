// SPDX-License-Identifier: MIT
// Win64 adapter selection with a model of the Venus capability query and DXVK.
// The descriptors, registration, display LUID and default adapter are real WXE.
#include "card.h"
#include "factory.h"
#include "swap_create.h"
// Reuse the private monitor and mode types for the display stubs.
#include "output.c"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern uint64_t WxeVenusAdapter(unsigned, unsigned, unsigned, const char *, uint64_t);
extern void *d3d9_card(unsigned);

static unsigned queries, loads, adapters, releases;
static int available;

unsigned WxeVenusCaps(unsigned *caps, unsigned bytes) {
    assert(bytes == ((1u << 31) | 256u));
    queries++;
    if (!available) return 0;
    memset(caps, 0, 256);
    caps[4] = caps[38] = 1;
    return 156;
}

static unsigned release(Object *f) { (void)f; ++releases; return 0; }
static unsigned count(Object *f) { (void)f; return adapters; }
static const void *const methods[] = { NULL, NULL, release, NULL, count };
static Object factory9 = {methods, 1};
static Object *create9(unsigned sdk) { assert(sdk == 32); return &factory9; }
uintptr_t LoadLibraryW(const uint16_t *name) {
    static const uint16_t path[] = u"C:\\Windows\\System32\\wxe-d3d9.dll";
    static const uint16_t vulkan[] = u"C:\\Windows\\System32\\wxe-vulkan-card.dll";
    if (!memcmp(name, vulkan, sizeof path)) {
        assert(!memcmp(name, vulkan, sizeof vulkan));
        return 0; // inventory already published
    }
    assert(!memcmp(name, path, sizeof path));
    loads++;
    return 1;
}
void *GetProcAddress(uintptr_t module, const char *name) {
    assert(module == 1 && !strcmp(name, "Direct3DCreate9"));
    return create9;
}
uintptr_t GetModuleHandleW(const uint16_t *name) { (void)name; return 0; }
static int service; // whether this is the graphics service
unsigned GetEnvironmentVariableW(const uint16_t *key, uint16_t *out, unsigned n) {
    if (!memcmp(key, u"WXE_DRIVER_CARDS", 34)) return service ? out[0] = '1', out[1] = 0, 1 : 0;
    (void)key; (void)out; (void)n; return 0;
}

// Unused methods of the DXGI objects.
const Guid dx_device_id = {0};

int GlobalMemoryStatusEx(void *p) { (void)p; abort(); }
int FreeLibrary(uintptr_t h) { (void)h; abort(); }
int SwitchToThread(void) { abort(); }
int d3d_gpu_available(void) { return 0; }
void d3d_cleanup(Object *o) { (void)o; }
uintptr_t GetProcessHeap(void) { return 1; }
void *HeapAlloc(uintptr_t heap, unsigned flags, size_t size) {
    assert(heap == 1 && flags == 8);
    return calloc(1, size);
}
int HeapFree(uintptr_t heap, unsigned flags, void *p) {
    assert(heap == 1 && !flags);
    free(p);
    return 1;
}
Hr factory_swapchain(Object *f, void *raw, void *desc, void **out) {
    (void)f; (void)raw; (void)desc; (void)out; abort();
}
Hr swap_for_window(Object *f, void *device, uintptr_t window, const SwapDesc1 *desc,
                   const FullscreenDesc *full, void *output, void **out) {
    (void)f; (void)device; (void)window; (void)desc; (void)full; (void)output; (void)out; abort();
}
Hr swap_for_composition(Object *f, void *device, const SwapDesc1 *desc, void *output, void **out) {
    (void)f; (void)device; (void)desc; (void)output; (void)out; abort();
}

// Explicit device selection uses the same LUID through IDXGIFactory4.
static void check_factory(uint64_t luid) {
    static const Guid id = {0x1bc6ea02,0xef36,0x464f,{0xbf,0x0c,0x21,0xca,0x39,0xe5,0x16,0x8a}};
    void *raw = NULL, *first = NULL, *match = NULL;
    assert(!CreateDXGIFactory1(&id, &raw));
    Object *factory = raw;
    typedef Hr (*EnumAdapters1)(Object *, unsigned, void **);
    typedef Hr (*ByLuid)(Object *, uint64_t, const Guid *, void **);
    assert(!((EnumAdapters1)factory->methods[12])(factory, 0, &first));
    assert(!((ByLuid)factory->methods[26])(factory, luid, &dx_adapter1_id, &match));
    assert(first == match);
    assert(com_release(factory) == 2);
    assert(dx_adapter_release(match) == 1);
    AdapterDesc1 actual;
    assert(!dx_adapter_desc1(first, &actual) && actual.desc.luid == luid);
    assert(!dx_adapter_release(first));
}
int QueryPerformanceCounter(uint64_t *value) { (void)value; abort(); }
int QueryPerformanceFrequency(uint64_t *value) { (void)value; abort(); }
void Sleep(unsigned ms) { (void)ms; abort(); }
int dx_color_format(unsigned format) { return format == DX_RGBA8; }
int EnumDisplaySettingsW(const uint16_t *name, unsigned index, Mode *mode) {
    assert(!name && mode->size == sizeof *mode);
    if (index) return 0;
    mode->width = 1024;
    mode->height = 768;
    mode->frequency = 60;
    return 1;
}
uintptr_t MonitorFromWindow(uintptr_t window, unsigned flags) {
    (void)window; (void)flags; abort();
}
int GetMonitorInfoW(uintptr_t handle, Monitor *monitor) {
    (void)handle; (void)monitor; abort();
}

static int check_monitor(const char *phase, DxBackend *expected) {
    void *out = NULL;
    Hr hr = dx_output(&out);
    printf("monitor %s hr=%08x\n", phase, hr);
    if (hr) return 0;
    Output *output = out;
    void *parent = NULL;
    assert(!output_parent(output, &dx_adapter1_id, &parent));
    assert(parent == &expected->adapter);
    assert(dx_adapter_release(parent) == 1);
    unsigned n = 1;
    ModeDesc mode;
    assert(!output_modes(&output->base, DX_RGBA8, 0, &n, &mode));
    assert(n == 1 && mode.width == 1024 && mode.height == 768);
    assert(output_release(&output->base) == 0);
    assert(expected->adapter.refs == 0);
    return 1;
}

// A model of two cards with a driver of their own. The second one does not draw and has no name.
typedef struct { unsigned adapter, luid[2], sources, precise; } Found;
typedef struct { unsigned count; Found *list; } Cards;
typedef struct { unsigned adapter, type; void *data; unsigned bytes; } Question;
static int drivers, opened;
unsigned D3DKMTEnumAdapters2(Cards *cards) {
    assert(cards->count >= 2);
    if (!drivers) return 0xc0000022u;
    cards->count = 2;
    for (unsigned i = 0; i < 2; ++i) cards->list[i] = (Found){7 + i, {0x20 + i, 1}, 1, 0}, ++opened;
    return 0;
}
unsigned D3DKMTCloseAdapter(const unsigned *adapter) { assert(*adapter - 7 < 2); --opened; return 0; }
unsigned D3DKMTQueryAdapterInfo(Question *q) {
    const unsigned second = q->adapter - 7;
    assert(second < 2);
    if (q->type == 31 && q->bytes == 28) {
        memcpy(q->data, (unsigned[7]){0, 0x8086, 0x9b41 + second, 0x17aa, 0x22b1, 2, 1}, 28);
        return 0;
    }
    if (second) return 0xc00000bbu;
    if (q->type == 3 && q->bytes == 24) {
        memcpy(q->data, (uint64_t[3]){4096, 0, 1 << 20}, 24);
        return 0;
    }
    assert(q->type == 48 && q->bytes == 528 + 16 + 256);
    unsigned *words = q->data;
    assert(words[0] == 1 && !memcmp(words + 2, u"DriverDesc", 22) && words[132] == 1);
    words[134] = 10, words[135] = 0;
    memcpy(words + 136, u"Model", 12);
    return 0;
}
static void check_drivers(void) {
    static const Guid id = {0x1bc6ea02,0xef36,0x464f,{0xbf,0x0c,0x21,0xca,0x39,0xe5,0x16,0x8a}};
    typedef Hr (*EnumAdapters1)(Object *, unsigned, void **);
    void *raw = NULL, *adapter[3] = {0}, *none;
    // Every other program finds the processor alone.
    assert(!CreateDXGIFactory1(&id, &raw));
    assert(!((EnumAdapters1)((Object *)raw)->methods[12])(raw, 0, &none) && !dx_adapter_release(none));
    assert(((EnumAdapters1)((Object *)raw)->methods[12])(raw, 1, &none) == NOT_FOUND);
    com_release(raw);
    service = 1;
    assert(!CreateDXGIFactory1(&id, &raw));
    EnumAdapters1 list = (EnumAdapters1)((Object *)raw)->methods[12];
    for (unsigned i = 0; i < 3; ++i) assert(!list(raw, i, &adapter[i]));
    assert(list(raw, 3, &none) == NOT_FOUND && !opened);
    com_release(raw); // The adapters keep their descriptions alive.
    AdapterDesc1 d[3];
    for (unsigned i = 0; i < 3; ++i) assert(!dx_adapter_desc1(adapter[i], &d[i]));
    assert(d[0].flags == 2 && !d[0].desc.vendor && !d[1].flags && !d[2].flags);
    assert(d[1].desc.vendor == 0x8086 && d[1].desc.device == 0x9b41 && d[1].desc.subsystem == 0x22b117aau);
    assert(d[1].desc.revision == 2 && d[1].desc.luid == 0x100000020ull && d[1].desc.video == 4096 && d[1].desc.shared == 1 << 20);
    assert(!memcmp(d[1].desc.name, u"Model", 12));
    assert(d[2].desc.device == 0x9b42 && d[2].desc.luid == 0x100000021ull && !d[2].desc.video && d[2].desc.name[0] == 'G');
    for (unsigned i = 0; i < 3; ++i) assert(!dx_adapter_release(adapter[i]));
    puts("Driver cards: listed after the processor, same identifiers as in the kernel");
}

static int check_slot(unsigned slot) {
    static Object *retained;
    static uint64_t previous;
    unsigned device = 0x100 + slot;
    uint64_t luid = WxeVenusAdapter(slot, 0x1234, device, "model", 4096);
    assert(luid && wxe_display_luid() == luid);
    check_factory(luid);
    AdapterDesc1 actual;
    Object *selected = card_adapter();
    assert(!dx_adapter_desc1((DxBackend *)selected, &actual));
    if (retained) {
        AdapterDesc1 old;
        assert(!dx_adapter_desc1((DxBackend *)retained, &old));
        assert(old.desc.luid == previous);
        assert(dx_adapter_release(retained) == 0);
    }
    retained = NULL;
    if (slot) {
        retained = selected;
        assert(dx_adapter_retain(retained) == 1);
        previous = actual.desc.luid;
    }
    printf("slot=%u display=%llx device=%llx flags=%u\n", slot,
           (unsigned long long)luid, (unsigned long long)actual.desc.luid, actual.flags);
    return actual.desc.luid == luid && !actual.flags && actual.desc.vendor == 0x1234 &&
           actual.desc.device == device && actual.desc.video == 4096;
}

int main(int argc, char **argv) {
    (void)argv;
    available = argc == 1;
    assert(card_adapter() == &dx_backends[0].adapter); // no registration yet
    assert(!d3d9_card(32));
    assert(queries == 1);
    if (!available) {
        assert(!loads && !releases);
        assert(check_monitor("software", &dx_backends[0]));
        drivers = argc > 2;
        if (drivers) check_drivers();
        puts("No card: software fallback");
        return 0;
    }
    assert(loads == 1 && releases == 1);
    adapters = 1;
    assert(d3d9_card(32) == &factory9 && loads == 2 && releases == 1);
    assert(!WxeVenusAdapter(VENUS_SLOTS, 1, 2, "outside", 0));
    int good = check_slot(VENUS_SLOTS - 1);
    good &= check_slot(1);
    good &= check_slot(0);
    DxBackend *display = (DxBackend *)card_adapter();
    good &= check_monitor("card", display);
    card_use(0);
    assert(!d3d9_card(32) && loads == 2 && queries == 1);
    assert(card_adapter() == &dx_backends[0].adapter);
    good &= check_monitor("fallback", display);
    return !good;
}
