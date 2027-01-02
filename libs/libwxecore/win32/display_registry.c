// SPDX-License-Identifier: MIT
// D3DKMTQueryAdapterInfo with KMTQAITYPE_QUERYREGISTRY, for PE32 and PE32+. The
// Vulkan loader finds the driver of a card this way: it asks for the value
// VulkanDriverName in the key of the card. The kernel knows no registry, so
// the library in the program follows Enum\PCI to the key of the class.
#include "display_registry.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
typedef uintptr_t Key;
long API RegOpenKeyExW(Key, const u16 *, u32, u32, Key *);
long API RegEnumKeyExW(Key, u32, u16 *, u32 *, u32 *, u16 *, u32 *, u32 *);
long API RegQueryValueExW(Key, const u16 *, u32 *, u32 *, void *, u32 *);
long API RegCloseKey(Key);

enum { MACHINE = 0x80000002u, READ = 0x20019, TEXT = 1, MORE = 234, UNITS = 260, HEAD = 544, MOST = 1 << 20 };
enum { SERVICE_KEY = 0, ADAPTER_KEY = 1 };         // D3DDDI_QUERYREGISTRY_TYPE
enum { FOUND = 0, TOO_SHORT = 1, FAILED = 2 };     // D3DDDI_QUERYREGISTRY_STATUS
enum { INVALID = 0xc000000du, WRONG_TYPE = 0xc0000024u, NOT_FOUND = 0xc0000034u, REFUSED = 0xc00000bbu };

// D3DDDI_QUERYREGISTRY_INFO, the same in both widths
typedef struct {
    u32 query, flags;
    u16 name[UNITS];
    u32 type, card, bytes, status;
    uint8_t value[8];
} Query;
_Static_assert(offsetof(Query, value) == HEAD && sizeof(Query) == HEAD + 8, "D3DDDI_QUERYREGISTRY_INFO");

typedef struct { u16 text[UNITS]; u32 units; } Text;
static void add(Text *to, const u16 *more) {
    while (*more && to->units < UNITS - 1) to->text[to->units++] = *more++;
    to->text[to->units] = 0;
}
static void number(Text *to, u32 value, u32 base, u32 digits) {
    u16 text[11] = {0};
    u32 at = 10;
    do text[--at] = L"0123456789ABCDEF"[value % base], value /= base;
    while (at && (value || 10 - at < digits));
    add(to, text + at);
}
static u16 upper(u16 c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static int begins(const u16 *text, const u16 *with) {
    for (; *with; ++text, ++with)
        if (upper(*text) != upper(*with)) return 0;
    return 1;
}
static int read_text(Key key, const u16 *name, Text *out) {
    u32 type, bytes = sizeof out->text - 2;
    if (RegQueryValueExW(key, name, NULL, &type, out->text, &bytes) || type != TEXT) return 0;
    out->text[out->units = bytes / 2] = 0;
    return out->text[0] != 0;
}

// The value `name` of the device at this place on the bus
static int device_text(const Card *card, const u16 *name, Text *out) {
    Text wanted = {{0}, 0}, where = {{0}, 0};
    add(&wanted, L"VEN_"), number(&wanted, card->vendor, 16, 4);
    add(&wanted, L"&DEV_"), number(&wanted, card->device, 16, 4);
    add(&where, L"PCI bus "), number(&where, card->place[0], 10, 1);
    add(&where, L", device "), number(&where, card->place[1], 10, 1);
    add(&where, L", function "), number(&where, card->place[2], 10, 1);
    Key root, model, device;
    if (RegOpenKeyExW(MACHINE, L"SYSTEM\\CurrentControlSet\\Enum\\PCI", 0, READ, &root)) return 0;
    int found = 0;
    u16 id[UNITS];
    for (u32 i = 0, units = UNITS; !found && !RegEnumKeyExW(root, i, id, &units, NULL, NULL, NULL, NULL); ++i, units = UNITS) {
        if (!begins(id, wanted.text) || RegOpenKeyExW(root, id, 0, READ, &model)) continue;
        units = UNITS;
        for (u32 j = 0; !found && !RegEnumKeyExW(model, j, id, &units, NULL, NULL, NULL, NULL); ++j, units = UNITS) {
            if (RegOpenKeyExW(model, id, 0, READ, &device)) continue;
            Text here;
            found = read_text(device, L"LocationInformation", &here) && here.units >= where.units &&
                    begins(here.text, where.text) && !here.text[where.units] && read_text(device, name, out);
            RegCloseKey(device);
        }
        RegCloseKey(model);
    }
    RegCloseKey(root);
    return found;
}

u32 wxe_display_registry(const Card *card, void *data, u32 bytes) {
    Query *query = data;
    if (!query || bytes < sizeof *query || bytes > MOST) return INVALID;
    query->status = FAILED, query->bytes = 0;
    if (query->card) return INVALID; // No card here is made of several.
    int terminated = 0;
    for (u32 i = 0; i < UNITS; ++i) terminated |= !query->name[i];
    if (!terminated) return INVALID;
    if (query->query != ADAPTER_KEY && query->query != SERVICE_KEY) return REFUSED;
    int service = query->query == SERVICE_KEY;
    Text name, path = {{0}, 0};
    if (!device_text(card, service ? L"Service" : L"Driver", &name)) return NOT_FOUND;
    add(&path, service ? L"SYSTEM\\CurrentControlSet\\Services\\" : L"SYSTEM\\CurrentControlSet\\Control\\Class\\");
    add(&path, name.text);
    Key key;
    if (RegOpenKeyExW(MACHINE, path.text, 0, READ, &key)) return NOT_FOUND;
    // The type comes first, so that a value of another type changes nothing.
    u32 type, size = 0, room = bytes - HEAD, result = 0;
    long error = RegQueryValueExW(key, query->name, NULL, &type, NULL, &size);
    if (error) result = NOT_FOUND;
    else if (type != query->type) result = WRONG_TYPE;
    else if (size > room) query->status = TOO_SHORT, query->bytes = size;
    else {
        size = room;
        error = RegQueryValueExW(key, query->name, NULL, &type, query->value, &size);
        if (error && error != MORE) result = NOT_FOUND;
        else query->status = error ? TOO_SHORT : FOUND, query->bytes = size;
    }
    RegCloseKey(key);
    return result;
}
