// SPDX-License-Identifier: MIT
// The path functions of api-ms-win-core-path that take flags, allocate their
// result or append to a path. The simple ones are in find.c and kernel64.c.
#include "path_cch.h"

enum {
    LONG_PATHS = 1, LONG_PROCESS = 2, SHORT_PROCESS = 4, KEEP_SEGMENTS = 8,
    EXTENDED = 0x10, TRAILING_SLASH = 0x20, SLASHES = 0x40, ALL = 0x7f,
    ROOM = 32768, SHORT = 260
};
static const long INVALID = (long)0x80070057u, NO_MEMORY = (long)0x8007000eu,
                  TOO_SMALL = (long)0x8007007au, TOO_LONG = (long)0x800700ceu;

DISPATCH_IMPORT uintptr_t LocalAlloc(u32, size_t);
DISPATCH_IMPORT uintptr_t LocalFree(uintptr_t);
DISPATCH_IMPORT long PathCchSkipRoot(const u16 *, const u16 **);
DISPATCH_IMPORT long PathCchCombineEx(u16 *, size_t, const u16 *, const u16 *, u32);
DISPATCH_IMPORT u32 PathCchRemoveFileSpec(u16 *, uintptr_t);

static int bad_flags(u32 flags) {
    u32 process = flags & (LONG_PROCESS | SHORT_PROCESS);
    return (flags & ~ALL) || process == (LONG_PROCESS | SHORT_PROCESS) ||
           ((process || flags & KEEP_SEGMENTS) && !(flags & LONG_PATHS)) ||
           (flags & (LONG_PATHS | EXTENDED)) == (LONG_PATHS | EXTENDED);
}
static size_t length(const u16 *s, size_t limit) {
    size_t n = 0;
    while (n < limit && s[n]) ++n;
    return n;
}
// Puts \\?\ or \\?\UNC\ in front of a full path. `path` has room for it.
static size_t extend(u16 *path, size_t n) {
    static const u16 share[] = L"\\\\?\\UNC\\";
    int unc = n > 1 && path[0] == '\\' && path[1] == '\\';
    if (!unc && (n < 3 || path[1] != ':' || path[2] != '\\')) return n; // not a full path
    if (unc && path[2] == '?') return n;
    size_t drop = unc ? 2 : 0, add = unc ? 8 : 4;
    for (size_t i = n + 1; i-- > drop;) path[i + add - drop] = path[i];
    for (size_t i = 0; i < add; ++i) path[i] = share[i];
    return n + add - drop;
}
// The finished path in a buffer for LocalFree.
static long resolve(const u16 *in, u32 flags, u16 **out, size_t *units) {
    *out = 0;
    size_t given = length(in, ROOM), limit = flags & (LONG_PATHS | EXTENDED) ? ROOM : SHORT;
    if (given == ROOM) return TOO_LONG;
    u16 *work = (u16 *)LocalAlloc(0, 3 * (ROOM + 16) * sizeof *work);
    if (!work) return NO_MEMORY;
    u16 *text = work + ROOM + 16, *scratch = text + ROOM + 16;
    for (size_t i = 0; i <= given; ++i) text[i] = flags & SLASHES && in[i] == '/' ? '\\' : in[i];
    long result = wxe_canonical_path(work, ROOM, text, scratch, limit, !!(flags & KEEP_SEGMENTS));
    if (result < 0) {
        LocalFree((uintptr_t)work);
        return result;
    }
    size_t n = length(work, ROOM);
    // A caller may concatenate a child name directly to a directory.
    // Preserve an explicit final separator after normalizing the input.
    int trailing = (flags & TRAILING_SLASH) || (given && text[given - 1] == '\\');
    if (trailing && n && work[n - 1] != '\\') work[n++] = '\\', work[n] = 0;
    // A path beyond MAX_PATH needs the prefix, unless the process does without.
    if (flags & EXTENDED || (n >= SHORT && !(flags & LONG_PROCESS))) n = extend(work, n);
    if (n >= limit) {
        LocalFree((uintptr_t)work);
        return TOO_LONG;
    }
    *out = work;
    *units = n + 1;
    return 0;
}

long WIN(PathCchCanonicalizeEx, 16) PathCchCanonicalizeEx(u16 *out, size_t capacity, const u16 *in, u32 flags) {
    u16 *path;
    size_t units;
    if (!out || !capacity || capacity > ROOM) return INVALID;
    if (!in || bad_flags(flags)) return out[0] = 0, INVALID;
    long result = resolve(in, flags, &path, &units);
    if (result >= 0 && units > capacity) result = TOO_SMALL;
    for (size_t i = 0; result >= 0 && i < units; ++i) out[i] = path[i];
    if (result < 0) out[0] = 0;
    LocalFree((uintptr_t)path);
    return result;
}
long WIN(PathAllocCanonicalize, 12) PathAllocCanonicalize(const u16 *in, u32 flags, u16 **out) {
    u16 *path;
    size_t units;
    if (!out) return INVALID;
    *out = 0;
    if (!in || bad_flags(flags)) return INVALID;
    long result = resolve(in, flags, &path, &units);
    if (result < 0) return result;
    u16 *copy = (u16 *)LocalAlloc(0, units * sizeof *copy);
    for (size_t i = 0; copy && i < units; ++i) copy[i] = path[i];
    LocalFree((uintptr_t)path);
    *out = copy;
    return copy ? 0 : NO_MEMORY;
}
long WIN(PathCchCombine, 16) PathCchCombine(u16 *out, size_t capacity, const u16 *base, const u16 *more) {
    return PathCchCombineEx(out, capacity, base, more, 0);
}
// Backslashes at the start of `more` do not make it a path of its own, \\server does.
long WIN(PathCchAppendEx, 16) PathCchAppendEx(u16 *path, size_t capacity, const u16 *more, u32 flags) {
    if (!path || !capacity || capacity > ROOM || length(path, capacity) == capacity) return INVALID;
    if (more && more[0] == '\\' && more[1] != '\\') ++more;
    return PathCchCombineEx(path, capacity, path, more, flags);
}
long WIN(PathCchAppend, 12) PathCchAppend(u16 *path, size_t capacity, const u16 *more) {
    return PathCchAppendEx(path, capacity, more, 0);
}
// S_FALSE when the path already ends in a backslash.
long WIN(PathCchAddBackslash, 8) PathCchAddBackslash(u16 *path, size_t capacity) {
    if (!path || !capacity || capacity > ROOM) return INVALID;
    size_t n = length(path, capacity);
    if (n == capacity) return INVALID;
    if (n && path[n - 1] == '\\') return 1;
    if (n + 2 > capacity) return TOO_SMALL;
    path[n] = '\\';
    path[n + 1] = 0;
    return 0;
}
int WIN(PathCchIsRoot, 4) PathCchIsRoot(const u16 *path) {
    const u16 *end;
    if (!path || !*path || PathCchSkipRoot(path, &end) < 0 || *end) return 0;
    return path[1] != ':' || path[2] == '\\'; // "C:" is the current folder of C
}
