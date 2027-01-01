// SPDX-License-Identifier: MIT
// The registry query of the Vulkan loader against a registry that exists only here.
// clang -fshort-wchar -fdeclspec -fms-extensions -Wall -Wextra -Wno-ignored-attributes
//     tests/compat/display_registry.c -o build/display_registry && build/display_registry
#include "../../libs/libwxecore/win32/display_registry.c"
#include <stdio.h>
#include <string.h>
#define CLASS L"SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}\\0001"
#define PCI L"SYSTEM\\CurrentControlSet\\Enum\\PCI"
#define MODEL PCI L"\\VEN_10DE&DEV_2B85&SUBSYS_00000000&REV_A1"
static const struct { const u16 *path, *name; u32 type; const u16 *value; u32 bytes; } values[] = {
    {MODEL L"\\0", L"LocationInformation", 1, L"PCI bus 11, device 0, function 0", 66},
    {MODEL L"\\0", L"Driver", 1, L"{4d36e968-e325-11ce-bfc1-08002be10318}\\0000", 88},
    {MODEL L"\\1", L"LocationInformation", 1, L"PCI bus 1, device 0, function 0", 64},
    {MODEL L"\\1", L"Driver", 1, L"{4d36e968-e325-11ce-bfc1-08002be10318}\\0001", 88},
    {MODEL L"\\1", L"Service", 1, L"nvlddmkm", 18},
    {CLASS, L"VulkanDriverName", 7, L"C:\\a.json\0C:\\b.json\0", 42},
    {CLASS, L"Short", 4, L"\x1234", 4},
    {L"SYSTEM\\CurrentControlSet\\Services\\nvlddmkm", L"Start", 4, L"\3", 4},
};
enum { COUNT = sizeof values / sizeof *values };
static const u16 *const keys[] = {PCI, PCI L"\\VEN_8086&DEV_9B41", MODEL, MODEL L"\\0", MODEL L"\\1", CLASS,
                                  L"SYSTEM\\CurrentControlSet\\Services\\nvlddmkm"};
enum { KEYS = sizeof keys / sizeof *keys };
static int opened;
static u32 length(const u16 *t) { u32 n = 0; while (t[n]) n++; return n; }
static int equal(const u16 *a, const u16 *b) { return length(a) == length(b) && begins(a, b); }
long RegOpenKeyExW(Key key, const u16 *name, u32 options, u32 access, Key *out) {
    Text path = {{0}, 0};
    (void)options, (void)access;
    if (key != MACHINE) add(&path, keys[key - 1]), add(&path, L"\\");
    add(&path, name);
    for (u32 i = 0; i < KEYS; ++i)
        if (equal(path.text, keys[i])) return opened++, *out = i + 1, 0;
    return 2;
}
long RegCloseKey(Key key) { return (void)key, opened--, 0; }
long RegEnumKeyExW(Key key, u32 index, u16 *name, u32 *units, u32 *a, u16 *b, u32 *c, u32 *d) {
    (void)a, (void)b, (void)c, (void)d;
    const u16 *path = keys[key - 1];
    u32 n = length(path);
    for (u32 i = 0; i < KEYS; ++i) {
        const u16 *rest = keys[i] + n + 1;
        if (length(keys[i]) <= n || !begins(keys[i], path) || keys[i][n] != '\\') continue;
        int deeper = 0;
        for (const u16 *p = rest; *p; ++p) deeper |= *p == '\\';
        if (deeper || index--) continue;
        memcpy(name, rest, 2 * length(rest) + 2);
        return *units = length(rest), 0;
    }
    return 259;
}
long RegQueryValueExW(Key key, const u16 *name, u32 *r, u32 *type, void *data, u32 *bytes) {
    (void)r;
    for (u32 i = 0; i < COUNT; ++i) {
        if (!equal(values[i].path, keys[key - 1]) || !equal(values[i].name, name)) continue;
        u32 room = *bytes;
        *type = values[i].type, *bytes = values[i].bytes;
        if (data && room < *bytes) return MORE;
        if (data) memcpy(data, values[i].value, *bytes);
        return 0;
    }
    return 2;
}

static union { Query q; uint8_t bytes[sizeof(Query) + 64]; } ask;
static u32 run(Card card, const u16 *name, u32 kind, u32 type, u32 bytes) {
    memset(&ask, 0xaa, sizeof ask);
    ask.q.query = kind, ask.q.flags = 1, ask.q.type = type, ask.q.card = 0;
    memcpy(ask.q.name, name, 2 * length(name) + 2);
    return wxe_display_registry(&card, &ask, bytes);
}
#define CHECK(c) do { if (!(c)) return printf("line %d\n", __LINE__), 1; } while (0)
int main(void) {
    const Card card = {{1, 0, 0}, 0x10de, 0x2b85}, other = {{2, 0, 0}, 0x10de, 0x2b85}, model = {{1, 0, 0}, 0x10de, 0x2b8};
    const u16 *vulkan = L"VulkanDriverName";
    // As the loader does it: first without room, then with it.
    CHECK(!run(card, vulkan, ADAPTER_KEY, 7, sizeof(Query)) && ask.q.status == TOO_SHORT && ask.q.bytes == 42);
    CHECK(ask.bytes[sizeof(Query)] == 0xaa);
    CHECK(!run(card, vulkan, ADAPTER_KEY, 7, sizeof(Query) + 42) && ask.q.status == FOUND && ask.q.bytes == 42);
    CHECK(!memcmp(ask.q.value, L"C:\\a.json\0C:\\b.json\0", 42) && ask.bytes[HEAD + 42] == 0xaa);
    CHECK(run(card, vulkan, ADAPTER_KEY, 1, sizeof ask) == WRONG_TYPE && ask.q.status == FAILED);
    CHECK(run(card, L"Missing", ADAPTER_KEY, 1, sizeof ask) == NOT_FOUND);
    CHECK(run(other, vulkan, ADAPTER_KEY, 7, sizeof ask) == NOT_FOUND);
    CHECK(run(model, vulkan, ADAPTER_KEY, 7, sizeof ask) == NOT_FOUND);
    CHECK(!run(card, L"Short", ADAPTER_KEY, 4, sizeof(Query)) && ask.q.status == FOUND && ask.q.bytes == 4);
    CHECK(!run(card, L"start", SERVICE_KEY, 4, sizeof(Query)) && ask.q.value[0] == 3);
    CHECK(run(card, vulkan, 2, 7, sizeof ask) == REFUSED && run(card, vulkan, 1, 7, sizeof(Query) - 1) == INVALID);
    ask.q.card = 1;
    CHECK(wxe_display_registry(&card, &ask, sizeof ask) == INVALID);
    memset(&ask, 0xaa, sizeof ask), ask.q.query = 1, ask.q.card = 0;
    CHECK(wxe_display_registry(&card, &ask, sizeof ask) == INVALID);
    CHECK(!opened);
    puts("registry query of the Vulkan loader: ok");
}
