// SPDX-License-Identifier: MIT
// The Vulkan driver of Intel finds its card with DXGI and only then asks the
// kernel for it. In the graphics service there is no Vulkan yet that could name
// the cards, because this driver is about to offer it. So they come from the
// kernel, with the same identifier. Only the service asks for that: another program
// might take such a card and then get no Direct3D device on it. Cards of other makers
// stay out: their drivers do without.
#include "driver_cards.h"

typedef struct { unsigned adapter, luid[2], sources, precise; } Found;     // D3DKMT_ADAPTERINFO
typedef struct { unsigned count; Found *list; } Cards;                     // D3DKMT_ENUMADAPTERS2
typedef struct { unsigned adapter, type; void *data; unsigned bytes; } Question; // D3DKMT_QUERYADAPTERINFO
typedef struct { // D3DDDI_QUERYREGISTRY_INFO with room for a name
    unsigned query, flags;
    uint16_t name[260];
    unsigned type, card, bytes, status;
    uint16_t value[128];
} Registry;
enum { MEMORY = 3, NAMES = 31, REGISTRY = 48, ADAPTER_KEY = 1, TEXT = 1, MOST = 16, INTEL = 0x8086 };

__declspec(dllimport) unsigned GetEnvironmentVariableW(const uint16_t *, uint16_t *, unsigned);
unsigned D3DKMTEnumAdapters2(Cards *);
unsigned D3DKMTQueryAdapterInfo(Question *);
unsigned D3DKMTCloseAdapter(const unsigned *);

static void name_of(unsigned adapter, uint16_t out[128]) {
    static const uint16_t key[] = u"DriverDesc", unknown[] = u"Graphics card";
    Registry r = {.query = ADAPTER_KEY, .type = TEXT};
    for (unsigned i = 0; i < sizeof key / 2; ++i) r.name[i] = key[i];
    Question q = {adapter, REGISTRY, &r, sizeof r};
    if (D3DKMTQueryAdapterInfo(&q) || r.status || !r.value[0]) {
        for (unsigned i = 0; i < sizeof unknown / 2; ++i) out[i] = unknown[i];
        return;
    }
    for (unsigned i = 0; i < 127 && 2 * i < r.bytes && r.value[i]; ++i) out[i] = r.value[i];
}

unsigned driver_cards(AdapterDesc *out) {
    Found found[MOST] = {0};
    Cards cards = {MOST, found};
    uint16_t wanted[2];
    unsigned count = 0;
    if (GetEnvironmentVariableW(u"WXE_DRIVER_CARDS", wanted, 2) != 1 || wanted[0] != '1') return 0;
    if (D3DKMTEnumAdapters2(&cards)) return 0;
    for (unsigned i = 0; i < cards.count && i < MOST; ++i) {
        unsigned names[7] = {0};
        uint64_t memory[3] = {0};
        Question who = {found[i].adapter, NAMES, names, sizeof names};
        Question size = {found[i].adapter, MEMORY, memory, sizeof memory};
        if (count < DRIVER_CARDS && !D3DKMTQueryAdapterInfo(&who) && names[1] == INTEL) {
            AdapterDesc *d = &out[count++];
            *d = (AdapterDesc){.vendor = names[1], .device = names[2], .subsystem = names[3] | names[4] << 16,
                               .revision = names[5], .luid = found[i].luid[0] | (uint64_t)found[i].luid[1] << 32};
            // A card that does not draw has no memory to tell about.
            if (!D3DKMTQueryAdapterInfo(&size))
                d->video = memory[0], d->system = memory[1], d->shared = memory[2];
            name_of(found[i].adapter, d->name);
        }
        D3DKMTCloseAdapter(&found[i].adapter);
    }
    return count;
}
