// SPDX-License-Identifier: MIT
// Opaque WXE file-system ITEMIDLIST. Each component has a byte count,
// a private tag and UTF-16 text. The final zero count ends the list.
#pragma once
enum { ITEM_TAG = 0x5857, ITEM_LIMIT = 260 };
static int item_component(const uint16_t *name, unsigned n, int drive) {
    if (drive) return n == 2 && name[1] == ':' &&
        (name[0] | 32) >= 'a' && (name[0] | 32) <= 'z';
    if (!n || (name[0] == '.' && (n == 1 || (n == 2 && name[1] == '.')))) return 0;
    for (unsigned i = 0; i < n; ++i) {
        uint16_t c = name[i];
        if (c < 32 || c == ':' || c == '?' || c == '*' || c == '"' ||
            c == '<' || c == '>' || c == '|' || c == '/' || c == '\\') return 0;
    }
    return 1;
}
uint32_t WIN(SHParseDisplayName, 20)
SHParseDisplayName(const uint16_t *name, void *ctx, uint16_t **out, uint32_t mask, uint32_t *attrs) {
    (void)ctx;
    if (attrs) *attrs = 0;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!name || !*name) return INVALID_ARG;
    unsigned n = 0;
    while (n < ITEM_LIMIT && name[n]) ++n;
    if (n == ITEM_LIMIT) return 0x800700ceu;
    if (n < 3 || (name[2] != '\\' && name[2] != '/')) return 0x8007007bu;
    uint16_t buf[ITEM_LIMIT * 2 + 1];
    unsigned used = 0, start = 0;
    for (unsigned i = 0; i <= n; ++i) {
        if (i < n && name[i] != '\\' && name[i] != '/') continue;
        if (i == n && start == n) break;
        unsigned count = i - start;
        if (!item_component(name + start, count, !used)) return 0x8007007bu;
        buf[used++] = (uint16_t)((count + 2) * 2);
        buf[used++] = ITEM_TAG;
        while (start < i) buf[used++] = name[start++];
        ++start;
    }
    buf[used++] = 0;
    uint32_t flags = GetFileAttributesW(name);
    if (flags == UINT32_MAX) return 0x80070002u;
    uint16_t *list = CoTaskMemAlloc(used * sizeof(*list));
    if (!list) return 0x8007000eu;
    for (unsigned i = 0; i < used; ++i) list[i] = buf[i];
    *out = list;
    if (attrs) {
        uint32_t available = 0x40000000u; // SFGAO_FILESYSTEM
        if (flags & 16) available |= 0x20000000u;
        if (flags & 1) available |= 0x00040000u;
        if (flags & 2) available |= 0x00080000u;
        *attrs = mask & available;
    }
    return 0;
}
typedef uint16_t *ItemList;
ItemList WIN(ILCreateFromPathW, 4) ILCreateFromPathW(const uint16_t *name) {
    uint16_t *list;
    return SHParseDisplayName(name, NULL, &list, 0, NULL) ? NULL : list;
}
void WIN(ILFree, 4) ILFree(void *list) { CoTaskMemFree(list); }
int WIN(SHGetPathFromIDListW, 8)
SHGetPathFromIDListW(const uint16_t *list, uint16_t *path) {
    if (!path) return 0;
    path[0] = 0;
    if (!list || !*list) return 0;
    uint16_t buf[ITEM_LIMIT];
    unsigned n = 0;
    while (*list) {
        if ((*list & 1) || *list < 6 || *list > ITEM_LIMIT * 2 + 4 || list[1] != ITEM_TAG)
            return 0;
        unsigned count = *list / 2 - 2;
        if (n + !!n + count >= ITEM_LIMIT || !item_component(list + 2, count, !n))
            return 0;
        if (n) buf[n++] = '\\';
        for (unsigned i = 0; i < count; ++i) buf[n++] = list[i+2];
        list += count + 2;
    }
    if (n == 2) buf[n++] = '\\';
    buf[n] = 0;
    for (unsigned i = 0; i <= n; ++i) path[i] = buf[i];
    return 1;
}
