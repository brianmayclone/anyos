// SPDX-License-Identifier: MIT
// UiaLookupId: the number of a property, pattern, event or control type of UI
// Automation, which programs name by a GUID.
#include "dispatcher.h"
typedef struct { u16 kind, id; u32 guid[4]; } Identifier;
#define ID(kind, id, a, b, c, d) {kind, id - 10000, {a, b, c, d}},
static const Identifier identifiers[] = {
#include "uia_ids.inc"
};
#undef ID

// 0 for an identifier that is not known, as on an older Windows.
int WIN(UiaLookupId, 8) UiaLookupId(u32 kind, const u32 *guid) {
    if (!guid) return 0;
    for (u32 i = 0; i < sizeof identifiers / sizeof *identifiers; ++i) {
        const Identifier *entry = identifiers + i;
        if (entry->kind == kind && !__builtin_memcmp(entry->guid, guid, 16)) return entry->id + 10000;
    }
    return 0;
}
