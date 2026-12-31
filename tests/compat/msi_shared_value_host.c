// SPDX-License-Identifier: MIT
// Claims of several MSI products on one registry value (msi_shared_value.h),
// with a small registry that has a list for each width, as HKLM\SOFTWARE.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
typedef uint16_t Unit;
static struct { Unit id[17]; unsigned count; } lists[2][8];
static int broken; // writes fail
static unsigned upper(unsigned c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static int same(const Unit *a, const Unit *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static long RegOpenKeyExW(uintptr_t root, const Unit *path, unsigned options, unsigned access, uintptr_t *key) {
    (void)path, (void)options;
    if (root == 0x80000002u) *key = access & 0x100 ? 1 : 2;
    else *key = 1; // HKCU has one for both
    return 0;
}
static long RegCreateKeyExW(uintptr_t root, const Unit *path, unsigned a, Unit *b, unsigned c, unsigned access, void *d,
                            uintptr_t *key, unsigned *e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    return RegOpenKeyExW(root, path, 0, access, key);
}
static int find(uintptr_t key, const Unit *id) {
    for (int i = 0; i < 8; ++i)
        if (lists[key - 1][i].count && same(lists[key - 1][i].id, id)) return i;
    return -1;
}
static long RegQueryValueExW(uintptr_t key, const Unit *id, unsigned *r, unsigned *type, void *data, unsigned *size) {
    int i = find(key, id);
    (void)r;
    if (i < 0) return 2;
    *type = *size = 4;
    *(unsigned *)data = lists[key - 1][i].count;
    return 0;
}
static long RegSetValueExW(uintptr_t key, const Unit *id, unsigned r, unsigned type, const void *data, unsigned size) {
    (void)r, (void)type, (void)size;
    int i = find(key, id);
    if (broken) return 5;
    for (int k = 0; i < 0; ++k)
        if (!lists[key - 1][k].count) i = k;
    for (int k = 0; k < 17; ++k) lists[key - 1][i].id[k] = id[k];
    lists[key - 1][i].count = *(const unsigned *)data;
    return 0;
}
static long RegDeleteValueW(uintptr_t key, const Unit *id) {
    int i = find(key, id);
    if (i < 0) return 2;
    if (broken) return 5;
    lists[key - 1][i].count = 0;
    return 0;
}
static long RegCloseKey(uintptr_t key) { return !key; }
#include "../../libs/libwxecore/msi_shared_value.h"
#define CHECK(x) do { if (!(x)) { printf("line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

enum { X64 = 0x100, X86 = 0x200 };
static const uintptr_t MACHINE = 0x80000002u, USER = 0x80000001u;
static const Unit system_path[] = L"System\\Shared", software[] = L"SOFTWARE\\Shared", name[] = L"Marker";
static int add(uintptr_t root, const Unit *path, unsigned view, int differs) {
    return shared_value(root, view, path, name, 1, differs);
}
static int drop(uintptr_t root, const Unit *path, unsigned view, int differs) {
    return shared_value(root, view, path, name, -1, differs);
}
static int empty(void) {
    for (int i = 0; i < 16; ++i)
        if (lists[i / 8][i % 8].count) return 0;
    return 1;
}

int main(void) {
    const unsigned views[2] = {X64, X86};
    // The first product writes the value, the second one claims it. The value
    // stays until both are gone, in each order.
    for (int second = 0; second < 2; ++second)
        for (int leaves = 0; leaves < 2; ++leaves) {
            CHECK(add(MACHINE, system_path, views[second], 0) == SHARED_KEEP);
            CHECK(drop(MACHINE, system_path, views[leaves], 0) == SHARED_KEEP);
            CHECK(drop(MACHINE, system_path, views[!leaves], 0) == SHARED_DELETE);
            CHECK(empty());
        }
    // Claims that an older version left in the list of the other width, with
    // the mark of replaced content in it
    static const Unit list[] = L"x";
    uintptr_t key;
    CHECK(add(MACHINE, system_path, X64, 0) == SHARED_KEEP);
    CHECK(!RegOpenKeyExW(MACHINE, list, 0, X86, &key));
    unsigned marked = SHARED_MIXED | 1;
    CHECK(!RegSetValueExW(key, lists[0][0].id, 0, 4, &marked, 4));
    CHECK(drop(MACHINE, system_path, X64, 1) == SHARED_KEEP);
    CHECK(drop(MACHINE, system_path, X86, 1) == SHARED_KEEP);
    CHECK(drop(MACHINE, system_path, X64, 1) == SHARED_DELETE && empty());
    // Only the 32-bit list has one, and a failed write takes back the new
    // claim without touching the old one.
    unsigned one = 1;
    CHECK(!RegSetValueExW(key, lists[0][0].id, 0, 4, &one, 4));
    CHECK(add(MACHINE, system_path, X86, 0) == SHARED_KEEP && drop(MACHINE, system_path, X86, 0) == SHARED_KEEP);
    CHECK(!lists[0][0].count && lists[1][0].count == 1);
    CHECK(drop(MACHINE, system_path, X64, 0) == SHARED_KEEP && drop(MACHINE, system_path, X86, 0) == SHARED_DELETE);
    CHECK(empty());
    // HKLM\SOFTWARE is there for each width, and their claims are separate.
    CHECK(add(MACHINE, software, X86, 0) == SHARED_KEEP);
    CHECK(drop(MACHINE, software, X64, 0) == SHARED_DELETE);
    CHECK(drop(MACHINE, software, X86, 0) == SHARED_KEEP && drop(MACHINE, software, X86, 0) == SHARED_DELETE);
    CHECK(!shared_by_widths(MACHINE, L"SYSTEMS\\x") && shared_by_widths(MACHINE, L"system"));
    CHECK(shared_by_widths(MACHINE, L"Software\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\UTC"));
    // One list for both widths below HKCU, whatever the path
    CHECK(add(USER, system_path, X86, 0) == SHARED_KEEP && drop(USER, system_path, X64, 0) == SHARED_KEEP);
    CHECK(drop(USER, system_path, X86, 0) == SHARED_DELETE && empty());
    // Two products share the 32-bit COM server. Removing the sole native
    // owner must not consume the other view's reference or mixed flag.
    static const Unit server[] = L"Software\\Classes\\CLSID\\Demo\\InprocServer32";
    static const Unit neighbour[] = L"Software\\Classes\\CLSIDNeighbour";
    for (int i = 0; i < 2; ++i) {
        CHECK(add(USER, server, views[i], 1) == SHARED_KEEP);
        CHECK(drop(USER, server, views[!i], 0) == SHARED_DELETE);
        CHECK(drop(USER, server, views[i], 1) == SHARED_KEEP);
        CHECK(drop(USER, server, views[i], 1) == SHARED_DELETE && empty());
        CHECK(add(USER, neighbour, views[i], 0) == SHARED_KEEP);
        CHECK(drop(USER, neighbour, views[!i], 0) == SHARED_KEEP && empty());
    }
    // Changed by something else, and a list that cannot be written
    CHECK(drop(MACHINE, system_path, X64, 1) == SHARED_FAILED);
    broken = 1;
    CHECK(add(MACHINE, system_path, X64, 0) == SHARED_FAILED);
    puts("PASS claims on MSI values");
    return 0;
}
