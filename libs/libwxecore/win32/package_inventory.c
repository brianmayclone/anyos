// SPDX-License-Identifier: MIT
// Merely copying an executable into a directory does not register it.
#include "package_inventory.h"
extern u16 wxe_uppercase(u16);
extern int wxe_user_subkeys(const u16 *, int (*)(void *, const u16 *, unsigned), void *);
long __stdcall RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
long __stdcall RegCloseKey(uintptr_t);
long __stdcall RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);

long __stdcall RegCreateKeyExW(uintptr_t, const u16 *, u32, u16 *, u32, u32, void *, uintptr_t *, u32 *);
long __stdcall RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);
long __stdcall RegDeleteTreeW(uintptr_t, const u16 *);

const u16 package_repository[] =
    L"Software\\Classes\\Local "
    L"Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";

int package_name_char(u16 c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '.';
}
int package_same(const u16 *a, const u16 *b, u32 units) {
    for (u32 i = 0; i < units; ++i)
        if (wxe_uppercase(a[i]) != wxe_uppercase(b[i]))
            return 0;
    return 1;
}
u32 package_length(const u16 *text) {
    u32 n = 0;
    while (text[n]) ++n;
    return n;
}
u32 package_family_split(const u16 *family) {
    if (!family)
        return 0;
    u32 split = 0;
    while (split < 50 && package_name_char(family[split]))
        split++;
    if (split < 3 || family[split] != '_')
        return 0;
    for (u32 j = 1; j <= 13; j++) {
        u16 c = family[split + j];
        if (!package_name_char(c) || c == '-' || c == '.')
            return 0;
    }
    return family[split + 14] ? 0 : split;
}
u32 package_match(const PackageSearch *search, const u16 *full, u32 n) {
    // Registry names are folded to uppercase. Match both identity fields,
    // never a prefix.
    u32 pos = 0;
    while (pos < n && package_name_char(full[pos]))
        ++pos;
    if (pos < 3 || pos > 50 || n <= pos + 14 || n >= PACKAGE_NAME || full[pos] != '_')
        return 0;
    u32 split = pos;
    if (search->family && (pos != search->split || !package_same(full, search->family, pos + 1) ||
                           !package_same(full + n - 14, search->family + pos, 14)))
        return 0;
    for (u32 j = n - 13; j < n; j++)
        if (!package_name_char(full[j]) || full[j] == '-' || full[j] == '.')
            return 0;
    ++pos;
    for (u32 part = 0; part < 4; part++) {
        u32 value = 0, start = pos;
        while (pos < n && full[pos] >= '0' && full[pos] <= '9') {
            value = value * 10 + full[pos++] - '0';
            if (value > 65535 || pos - start > 5)
                return 0;
        }
        if (pos == start || pos >= n || full[pos++] != (part == 3 ? '_' : '.'))
            return 0;
    }
    u32 arch = pos;
    while (pos < n && package_name_char(full[pos]))
        ++pos;
    if (pos == arch || pos >= n || full[pos++] != '_')
        return 0;
    u32 resource = pos;
    while (pos < n && (package_name_char(full[pos]) || full[pos] == '~'))
        ++pos;
    return pos == n - 14 && pos - resource <= 30 ? split : 0;
}
static int collect(void *context, const u16 *name, u32 n) {
    PackageSearch *s = context;
    if (s->full && (n != s->split || !package_same(name, s->full, n)))
        return 0;
    u32 split = package_match(s, name, n);
    if (!split)
        return 0;
    if (s->count >= 4096)
        return 8;
    PackageEntry *m = malloc(sizeof *m + 2 * (n + 1));
    if (!m)
        return 8;
    m->length = n + 1;
    m->split = split;
    __builtin_memcpy(m->name, name, 2 * n);
    m->name[n] = 0;
    m->next = s->head;
    s->head = m;
    ++s->count;
    s->units += m->length;
    return 0;
}
enum { REPOSITORY = sizeof package_repository / 2, KEY_UNITS = REPOSITORY + PACKAGE_NAME };
static int key_of(const u16 *full, u16 path[KEY_UNITS]) {
    u32 n = package_length(full);
    if (!n || n >= PACKAGE_NAME)
        return 0;
    __builtin_memcpy(path, package_repository, sizeof package_repository);
    path[REPOSITORY - 1] = '\\';
    __builtin_memcpy(path + REPOSITORY, full, (n + 1) * 2);
    return 1;
}
int package_register(const u16 *full, const u16 *root) {
    u16 path[KEY_UNITS];
    uintptr_t key;
    if (!key_of(full, path))
        return 87;
    int err = RegCreateKeyExW(0x80000001u, path, 0, NULL, 0, 2, NULL, &key, NULL);
    if (err)
        return err;
    // Without a folder the entry names no package.
    err = RegSetValueExW(key, L"PackageID", 0, 1, full, (package_length(full) + 1) * 2);
    if (!err)
        err = RegSetValueExW(key, L"PackageRootFolder", 0, 1, root, (package_length(root) + 1) * 2);
    RegCloseKey(key);
    if (err)
        RegDeleteTreeW(0x80000001u, path);
    return err;
}
int package_unregister(const u16 *full) {
    u16 path[KEY_UNITS];
    return key_of(full, path) ? RegDeleteTreeW(0x80000001u, path) : 87;
}
int package_value(const u16 *full, const u16 *value, u16 *out, u32 units) {
    u16 path[KEY_UNITS];
    u32 kind = 0, bytes = (units - 1) * 2;
    if (!key_of(full, path))
        return 87;
    uintptr_t key;
    int err = RegOpenKeyExW(0x80000001u, path, 0, 1, &key);
    if (err)
        return err;
    err = RegQueryValueExW(key, value, NULL, &kind, out, &bytes);
    RegCloseKey(key);
    if (!err && kind != 1)
        err = 13;
    out[err ? 0 : bytes / 2] = 0;
    return err;
}
int package_find(PackageSearch *search) {
    int err = wxe_user_subkeys(package_repository, collect, search);
    if (err == 2)
        err = 0; // no packages registered by this user
    // The value keeps the case that the name of its key has lost.
    for (PackageEntry *e = err ? NULL : search->head; e; e = e->next) {
        u16 name[PACKAGE_NAME];
        if (!package_value(e->name, L"PackageID", name, PACKAGE_NAME) &&
            package_length(name) + 1 == e->length && package_same(name, e->name, e->length))
            __builtin_memcpy(e->name, name, e->length * 2);
    }
    return err;
}
void package_free(PackageEntry *head) {
    while (head) {
        PackageEntry *next = head->next;
        free(head);
        head = next;
    }
}
