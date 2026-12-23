// SPDX-License-Identifier: MIT
// Shared by the PE32 and PE32+ shlwapi.
// Shorten to C:\front...\name.ext, or cut the name when it alone is too long.
int WIN(PathCompactPathExW, 16) PathCompactPathExW(u16 *out, const u16 *path, u32 cap, u32 flags) {
    (void)flags;
    if (!out || !path) return 0;
    if (!cap) return 1;
    u32 n = 0, name = 0;
    for (; path[n]; ++n) if ((path[n] == '\\' || path[n] == '/') && path[n + 1]) name = n;
    u32 room = cap - 1;
    if (n <= room) {
        __builtin_memcpy(out, path, (n + 1) * 2);
        return 1;
    }
    u32 tail = n - name, used = 0;
    if (name && tail + 3 <= room) {
        for (; used < room - tail - 3; ++used) out[used] = path[used];
        for (int i = 0; i < 3; ++i) out[used++] = '.';
        while (name < n) out[used++] = path[name++];
    } else {
        if (name) { // keep the end of the path recognizable
            for (int i = 0; i < 3 && used < room; ++i) out[used++] = '.';
        }
        u32 stop = room >= used + 3 ? room - 3 : room;
        while (used < stop && name < n) out[used++] = path[name++];
        if (name < n) while (used < room) out[used++] = '.';
    }
    out[used] = 0;
    return 1;
}

u16 *WIN(PathRemoveBackslashW, 4) PathRemoveBackslashW(u16 *path) {
    if (!path) return NULL;
    u32 n = 0;
    while (path[n]) ++n;
    if (!n) return path;
    int root = (n == 3 && path[1] == ':') || n == 1;
    if (path[n - 1] == '\\' && !root) path[n - 1] = 0;
    return path + n - 1;
}

static u32 path_fold(u32 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
// "..\\" for each folder that leads out of from, then the rest of to. Fails
// when both do not share a drive or share.
int WIN(PathRelativePathToW, 20) PathRelativePathToW(u16 *out, const u16 *from, u32 from_kind, const u16 *to, u32 to_kind) {
    (void)to_kind;
    if (!out) return 0;
    *out = 0;
    if (!from || !to) return 0;
    // The common part ends at the last separator, or end, that both share.
    u32 i = 0, common = 0, used = 0;
    for (;; ++i) {
        int a = !from[i] || from[i] == '\\', b = !to[i] || to[i] == '\\';
        if (a && b) common = i;
        if (!from[i] || !to[i] || path_fold(from[i]) != path_fold(to[i])) break;
    }
    if (!common) return 0;
    u32 up = 0, last = 0;
    for (u32 k = common; from[k]; ++k) if (from[k] == '\\' && from[k + 1]) { ++up; last = k; }
    // The last part of a path to a file is no folder to leave.
    if (up && last && !(from_kind & 0x10)) --up;
    const u16 *rest = to + common;
    u32 n = 0;
    while (rest[n]) ++n;
    if (up * 3 + n + 2 > 260) return 0;
    if (!up) out[used++] = '.';
    for (u32 k = 0; k < up; ++k) {
        if (k) out[used++] = '\\';
        out[used++] = '.';
        out[used++] = '.';
    }
    __builtin_memcpy(out + used, rest, (n + 1) * 2);
    return 1;
}
