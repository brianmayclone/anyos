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
DISPATCH_IMPORT int API GetModuleHandleExA(u32, const char *, uintptr_t *);
DISPATCH_IMPORT u32 API GetModuleFileNameW(uintptr_t, u16 *, u32);
DISPATCH_IMPORT uintptr_t API CreateFileW(const u16 *, u32, u32, void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int API GetFileInformationByHandle(uintptr_t, void *);
DISPATCH_IMPORT int API CloseHandle(uintptr_t);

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

// KMTQAITYPE_UMDRIVERNAME and KMTQAITYPE_UMOPENGLINFO: the same names from the same key.
// Microsoft does not say whether the names may have a folder. The registry has whole paths.
enum { LIST = 7, NUMBER = 4, PATHS = 4 * UNITS };
enum { DIRECT3D_BYTES = 4 + 2 * UNITS, OPENGL_BYTES = 2 * UNITS + 8 };
#ifdef _M_IX86
#define THIS_WIDTH(name) name L"Wow"
#else
#define THIS_WIDTH(name) name
#endif
typedef union { Query query; uint8_t bytes[HEAD + 2 * PATHS]; } Answer;
static int value_of(const Card *card, const u16 *name, u32 type, Answer *out) {
    Text key = {{0}, 0};
    add(&key, name);
    *out = (Answer){{.query = ADAPTER_KEY, .type = type}};
    for (u32 i = 0; i < key.units; ++i) out->query.name[i] = key.text[i];
    return !wxe_display_registry(card, out, sizeof *out) && out->query.status == FOUND;
}
// The text with this position in a list, without what does not fit
static int entry(const Answer *list, u32 index, u16 *out) {
    const u16 *at = (const u16 *)(list->bytes + HEAD), *end = at + list->query.bytes / 2;
    for (; index && at < end; index--) {
        while (at < end && *at) at++;
        at++;
    }
    u32 n = 0;
    while (at + n < end && at[n] && n < UNITS) n++;
    if (!n || n == UNITS) return 0;
    for (u32 i = 0; i < UNITS; ++i) out[i] = i < n ? at[i] : 0;
    return 1;
}
// Which file this is: its volume and its number there
static int which(const u16 *path, u32 *volume, u32 *high, u32 *low) {
    u32 info[13]; // BY_HANDLE_FILE_INFORMATION
    uintptr_t file = CreateFileW(path, 0, 7, NULL, 3, 0, 0); // shared with all, must exist
    if (file == ~(uintptr_t)0) return 0;
    int good = GetFileInformationByHandle(file, info);
    CloseHandle(file);
    *volume = info[7], *high = info[11], *low = info[12];
    return good;
}
// A driver compares the folder in the answer with the one it runs from, and gives up
// if they differ. The registry has the one in the driver store, which is a link, and
// the graphics service loads from the folder behind it. So whoever is in that folder
// gets the name there. It has to be the same file. A process that draws for a program
// may not open files any more, so the two folders are kept once they were compared.
static struct { Text store, own; } kept;
static int keeping; // 1 while they are written, 2 afterwards
static int same_folders(const u16 *store, u32 length, const u16 *own) {
    return __atomic_load_n(&keeping, __ATOMIC_ACQUIRE) == 2 && length == kept.store.units && begins(store, kept.store.text) && begins(own, kept.own.text)
        && begins(kept.own.text, own);
}
static void beside(const void *caller, u16 *name) {
    uintptr_t module;
    Text path = {{0}, 0};
    u32 a[3], b[3], file = 0;
    if (!GetModuleHandleExA(4 | 2, caller, &module)) return; // by address, not counted
    path.units = GetModuleFileNameW(module, path.text, UNITS);
    if (!path.units || path.units >= UNITS) return;
    while (path.units && path.text[path.units - 1] != '\\') path.units--;
    for (u32 i = 0; name[i]; i++) if (name[i] == '\\') file = i + 1;
    u32 length = 0;
    while (name[file + length]) length++;
    if (!path.units || !file || path.units + length >= UNITS) return;
    path.text[path.units] = 0;
    if (!same_folders(name, file, path.text)) {
        Text own = path;
        int expected = 0;
        add(&path, name + file);
        if (!which(name, a, a + 1, a + 2) || !which(path.text, b, b + 1, b + 2) || a[0] != b[0] || a[1] != b[1] || a[2] != b[2]) return;
        if (__atomic_compare_exchange_n(&keeping, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
            for (u32 i = 0; i < file; i++) kept.store.text[i] = name[i];
            kept.store.units = file;
            kept.own = own;
            __atomic_store_n(&keeping, 2, __ATOMIC_RELEASE);
        }
    } else {
        add(&path, name + file);
    }
    for (u32 i = 0; i < UNITS; i++) name[i] = i < path.units ? path.text[i] : 0;
}
u32 wxe_display_library(const Card *card, u32 type, void *data, u32 bytes, const void *caller) {
    Answer answer;
    if (!data) return INVALID;
    if (type == LIBRARY_DIRECT3D) {
        struct { u32 version; u16 name[UNITS]; } *out = data; // D3DKMT_UMDFILENAMEINFO
        if (bytes != DIRECT3D_BYTES) return INVALID;
        if (!value_of(card, THIS_WIDTH(L"UserModeDriverName"), LIST, &answer) || !entry(&answer, out->version, out->name)) return NOT_FOUND;
        beside(caller, out->name);
        return 0;
    }
    struct { u16 name[UNITS]; u32 version, flags; } *out = data; // D3DKMT_OPENGLINFO
    if (bytes != OPENGL_BYTES) return INVALID;
    if (!value_of(card, THIS_WIDTH(L"OpenGLDriverName"), LIST, &answer) || !entry(&answer, 0, out->name)) return NOT_FOUND;
    beside(caller, out->name);
    // Makers write 1. Bit 0 of the flags is always set.
    out->version = value_of(card, THIS_WIDTH(L"OpenGLVersion"), NUMBER, &answer) ? *(u32 *)answer.query.value : 1;
    out->flags = value_of(card, THIS_WIDTH(L"OpenGLFlags"), NUMBER, &answer) ? *(u32 *)answer.query.value : 1;
    return 0;
}
