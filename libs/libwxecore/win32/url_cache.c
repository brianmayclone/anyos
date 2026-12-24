// SPDX-License-Identifier: MIT
// The WinINet cache: files in INetCache of the profile, each described by an
// index file that is named after its URL. Programs fill it themselves; WXE's
// own HTTP requests neither read nor write it. Nothing is evicted.
#include "dispatcher.h"
typedef uint8_t u8;
#ifdef _M_IX86
void *malloc(size_t);
void free(void *);
#else
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
static void *malloc(size_t n) { return HeapAlloc(GetProcessHeap(), 0, n); }
static void free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
DISPATCH_IMPORT int __stdcall DeleteFileW(const u16 *);
DISPATCH_IMPORT int __stdcall CreateDirectoryW(const u16 *, const void *);
DISPATCH_IMPORT void __stdcall GetSystemTimeAsFileTime(void *);
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
int __stdcall SHGetFolderPathW(uintptr_t, int, uintptr_t, u32, u16 *);

enum { PATH = 260, MAX_URL = 4096, MAX_HEADER = 65536, MAX_EXTENSION = 64, INVALID = 87, NOT_FOUND = 2, SMALL = 122,
       NO_MEMORY = 8, DENIED = 5, PROBES = 4, MAGIC = 0x31435557, NORMAL = 1 };
enum { MODIFIED, EXPIRES, ACCESSED, SYNCED, TIMES };
enum { URL, LOCAL, HEADER, EXTENSION, TEXTS };
typedef struct {
    u32 magic, type, uses, hits, exempt, units[TEXTS]; // with the terminator, 0 for none
    u32 size[2], times[TIMES][2];
} Record;
typedef struct {
    Record r;
    u16 text[];
} Entry;
// INTERNET_CACHE_ENTRY_INFOW
typedef struct {
    u32 bytes;
    u16 *url, *local;
    u32 type, uses, hits, size[2], times[TIMES][2];
    u16 *header;
    u32 header_units;
    u16 *extension;
    u32 exempt;
} Info;
_Static_assert(sizeof(Info) == (sizeof(void *) == 8 ? 112 : 80), "INTERNET_CACHE_ENTRY_INFOW");

typedef struct Lock {
    struct Lock *next;
    u32 count, doomed;
    u16 url[];
} Lock;
static Lock *locks;
static u32 busy, serial;
static void enter(void) {
    while (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void leave(void) { __atomic_store_n(&busy, 0, __ATOMIC_RELEASE); }
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
static u32 units(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void copy(void *out, const void *in, u32 bytes) {
    volatile u8 *to = out;
    const u8 *from = in;
    while (bytes--) *to++ = *from++;
}
static u32 append(u16 *path, u32 n, const u16 *text) {
    while (*text && n + 1 < PATH) path[n++] = *text++;
    path[n] = 0;
    return n;
}
static int url_ok(const u16 *url) {
    if (!url || !*url) return 0;
    for (u32 n = 0; n < MAX_URL; ++n)
        if (!url[n]) return 1;
    return 0;
}
// The cache folder with a final backslash.
static u32 folder(u16 *path, int create) {
    static const u16 *const parts[] = {L"\\Microsoft", L"\\Windows", L"\\INetCache", L"\\IE"};
    if (SHGetFolderPathW(0, 0x1c, 0, 0, path)) return 0; // CSIDL_LOCAL_APPDATA
    u32 n = units(path);
    if (n > PATH - 100) return 0;
    for (u32 i = 0; i < 4; ++i) {
        n = append(path, n, parts[i]);
        if (create) CreateDirectoryW(path, NULL);
    }
    return append(path, n, L"\\");
}
static u32 number(u16 *path, u32 n, uint64_t value, u32 digits) {
    while (digits--) path[n++] = (u16)"0123456789abcdef"[value >> 4 * digits & 15];
    path[n] = 0;
    return n;
}
static uint64_t hash(const u16 *url) {
    uint64_t h = 0xcbf29ce484222325ull;
    for (; *url; ++url) h = (h ^ *url) * 0x100000001b3ull;
    return h;
}
static const u16 *text_of(const Entry *e, u32 which) {
    const u16 *p = e->text;
    for (u32 i = 0; i < which; ++i) p += e->r.units[i];
    return e->r.units[which] ? p : NULL;
}
static Entry *load(const u16 *path) {
    uintptr_t h = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
    if (h == (uintptr_t)-1) return NULL;
    int64_t size;
    Entry *e = NULL;
    u32 n, total = 0;
    if (GetFileSizeEx(h, &size) && size >= (int64_t)sizeof(Record) && size < 1 << 20 && (e = malloc((u32)size))) {
        int ok = ReadFile(h, e, (u32)size, &n, NULL) && n == size && e->r.magic == MAGIC && e->r.units[URL];
        for (u32 i = 0; ok && i < TEXTS; ++i) {
            ok = e->r.units[i] <= MAX_HEADER + 1;
            total += e->r.units[i];
        }
        ok = ok && size == (int64_t)sizeof(Record) + 2 * (int64_t)total;
        for (u32 i = 0, end = 0; ok && i < TEXTS; ++i)
            if (e->r.units[i]) ok = !e->text[(end += e->r.units[i]) - 1];
        if (!ok) {
            free(e);
            e = NULL;
        }
    }
    dispatch_close(h);
    return e;
}
// The entry of a URL and the path of its index file. Without one, the path
// is a free place for it, or empty.
static Entry *find(const u16 *url, u16 *path, int create) {
    u16 vacant[PATH] = {0};
    u32 n = folder(path, create);
    if (!n) {
        path[0] = 0;
        return NULL;
    }
    uint64_t h = hash(url);
    for (u32 i = 0; i < PROBES; ++i) {
        append(path, number(path, n, h + i, 16), L".idx");
        Entry *e = load(path);
        if (e && same(text_of(e, URL), url)) return e;
        if (e) free(e);
        else if (!vacant[0]) copy(vacant, path, sizeof vacant);
    }
    copy(path, vacant, sizeof vacant);
    return NULL;
}
static int store(const u16 *path, const Entry *e) {
    u16 temp[PATH];
    u32 total = 0, n = units(path) - 4, done;
    for (u32 i = 0; i < TEXTS; ++i) total += e->r.units[i];
    copy(temp, path, n * 2);
    temp[n++] = '.';
    n = number(temp, n, GetCurrentThreadId(), 8);
    append(temp, number(temp, n, __atomic_add_fetch(&serial, 1, __ATOMIC_RELAXED), 8), L".tmp");
    uintptr_t h = CreateFileW(temp, 0x40000000, 0, NULL, 2, 0x80, 0);
    if (h == (uintptr_t)-1) return 0;
    u32 size = sizeof(Record) + 2 * total;
    int ok = WriteFile(h, e, size, &done, NULL) && done == size;
    u32 code = ok ? 0 : GetLastError();
    dispatch_close(h);
    if (ok && MoveFileExW(temp, path, 1)) return 1;
    if (ok) code = GetLastError();
    DeleteFileW(temp);
    return fail(code);
}
// Only files inside the cache are the cache's to delete.
static void remove_local(const u16 *local) {
    u16 dir[PATH];
    u32 n = local ? folder(dir, 0) : 0;
    if (!n) return;
    for (u32 i = 0; i < n; ++i)
        if (local[i] != dir[i]) return;
    for (const u16 *p = local + n; *p; ++p)
        if (*p == '\\' || *p == '/') return;
    DeleteFileW(local);
}
static int local_size(const u16 *local, u32 *size) {
    uintptr_t h = CreateFileW(local, 0x80, 7, NULL, 3, 0, 0);
    if (h == (uintptr_t)-1) return 0;
    int64_t bytes;
    int ok = GetFileSizeEx(h, &bytes);
    dispatch_close(h);
    if (ok) size[0] = (u32)bytes, size[1] = (u32)(bytes >> 32);
    return ok;
}
static Entry *build(const Record *r, const u16 *const *texts) {
    u32 total = 0;
    for (u32 i = 0; i < TEXTS; ++i) total += r->units[i];
    Entry *e = malloc(sizeof *e + 2 * total);
    if (!e) return NULL;
    e->r = *r;
    u16 *p = e->text;
    for (u32 i = 0; i < TEXTS; ++i) {
        if (!r->units[i]) continue;
        copy(p, texts[i], 2 * (r->units[i] - 1));
        p += r->units[i];
        p[-1] = 0;
    }
    return e;
}
static int fill(const Entry *e, Info *out, u32 *size) {
    u32 need = sizeof *out;
    for (u32 i = 0; i < TEXTS; ++i) need += 2 * e->r.units[i];
    u32 room = *size;
    *size = need;
    if (!out || room < need) return fail(SMALL);
    u16 *text[TEXTS], *p = (u16 *)(out + 1);
    for (u32 i = 0; i < TEXTS; ++i) {
        text[i] = e->r.units[i] ? p : NULL;
        copy(p, text_of(e, i), 2 * e->r.units[i]);
        p += e->r.units[i];
    }
    *out = (Info){.bytes = sizeof *out, .url = text[URL], .local = text[LOCAL], .type = e->r.type, .uses = e->r.uses,
                  .hits = e->r.hits, .header = text[HEADER], .header_units = e->r.units[HEADER] ? e->r.units[HEADER] - 1 : 0,
                  .extension = text[EXTENSION], .exempt = e->r.exempt};
    copy(out->size, e->r.size, sizeof out->size);
    copy(out->times, e->r.times, sizeof out->times);
    return 1;
}

int WIN(GetUrlCacheEntryInfoW, 12) GetUrlCacheEntryInfoW(const u16 *url, void *info, u32 *size) {
    u16 path[PATH];
    if (!url_ok(url) || !size) return fail(INVALID);
    Entry *e = find(url, path, 0);
    if (!e) return fail(NOT_FOUND);
    int ok = fill(e, info, size);
    free(e);
    return ok;
}
int WIN(CreateUrlCacheEntryW, 20)
CreateUrlCacheEntryW(const u16 *url, u32 expected, const u16 *extension, u16 *out, u32 reserved) {
    (void)expected, (void)reserved;
    u16 path[PATH];
    if (!url_ok(url) || !out || (extension && units(extension) >= MAX_EXTENSION)) return fail(INVALID);
    u32 n = folder(path, 1);
    if (!n) return fail(3);
    // The last part of the URL keeps the name readable.
    const u16 *last = url;
    for (const u16 *p = url; *p && *p != '?' && *p != '#'; ++p)
        if (*p == '/') last = p + 1;
    for (u32 i = 0; i < 40 && last[i] && last[i] != '?' && last[i] != '#' && last[i] != '.'; ++i) {
        u16 c = last[i];
        path[n++] = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '-' ? c : '_';
    }
    path[n++] = '_';
    u32 now[2];
    GetSystemTimeAsFileTime(now);
    for (u32 i = 0; i < 100; ++i) {
        u32 at = number(path, n, now[0] ^ GetCurrentThreadId() << 20 ^ __atomic_add_fetch(&serial, 1, __ATOMIC_RELAXED) * 0x9e3779b1u, 8);
        if (extension && *extension) {
            path[at++] = '.';
            for (const u16 *p = extension; *p; ++p)
                path[at++] = *p < 32 || *p == '\\' || *p == '/' || *p == ':' || *p == '*' || *p == '?' || *p == '"' ||
                             *p == '<' || *p == '>' || *p == '|' ? '_' : *p;
        }
        path[at] = 0;
        uintptr_t h = CreateFileW(path, 0x40000000, 0, NULL, 1, 0x80, 0); // CREATE_NEW
        if (h != (uintptr_t)-1) {
            dispatch_close(h);
            copy(out, path, 2 * (at + 1));
            return 1;
        }
        if (GetLastError() != 80 && GetLastError() != 183) return 0;
    }
    return fail(80);
}
int WIN(CommitUrlCacheEntryW, 44)
CommitUrlCacheEntryW(const u16 *url, const u16 *local, uint64_t expires, uint64_t modified, u32 type, const u16 *header,
                     u32 header_units, const u16 *extension, const u16 *original) {
    (void)original;
    u16 path[PATH];
    if (!url_ok(url) || (local && units(local) >= PATH) || (header_units && !header) || header_units > MAX_HEADER ||
        (extension && units(extension) >= MAX_EXTENSION)) return fail(INVALID);
    Record r = {.magic = MAGIC, .type = type | NORMAL, .uses = 0, .hits = 1};
    if (local && *local && !local_size(local, r.size)) return 0;
    const u16 *texts[] = {url, local, header, extension};
    r.units[URL] = units(url) + 1;
    r.units[LOCAL] = local && *local ? units(local) + 1 : 0;
    r.units[HEADER] = header_units ? header_units + 1 : 0;
    r.units[EXTENSION] = extension && *extension ? units(extension) + 1 : 0;
    copy(r.times[MODIFIED], &modified, 8);
    copy(r.times[EXPIRES], &expires, 8);
    GetSystemTimeAsFileTime(r.times[ACCESSED]);
    copy(r.times[SYNCED], r.times[ACCESSED], 8);
    Entry *old = find(url, path, 1);
    if (!path[0]) {
        if (old) free(old);
        return fail(112);
    }
    Entry *e = build(&r, texts);
    int ok = e ? store(path, e) : fail(NO_MEMORY);
    const u16 *before = old ? text_of(old, LOCAL) : NULL;
    if (ok && before && !(local && same(before, local))) remove_local(before);
    if (e) free(e);
    if (old) free(old);
    return ok;
}
int WIN(SetUrlCacheEntryInfoW, 12) SetUrlCacheEntryInfoW(const u16 *url, const void *data, u32 fields) {
    enum { ATTRIBUTE = 4, HITS = 0x10, MODTIME = 0x40, HEADERS = 0x400, EXEMPT = 0x800 };
    const Info *info = data;
    u16 path[PATH];
    if (!url_ok(url) || !info || (fields & ~0xfd4u)) return fail(INVALID);
    if ((fields & HEADERS) && ((info->header_units && !info->header) || info->header_units > MAX_HEADER)) return fail(INVALID);
    Entry *old = find(url, path, 0);
    if (!old) return fail(NOT_FOUND);
    Record r = old->r;
    const u16 *texts[TEXTS];
    for (u32 i = 0; i < TEXTS; ++i) texts[i] = text_of(old, i);
    if (fields & ATTRIBUTE) r.type = info->type | NORMAL;
    if (fields & HITS) r.hits = info->hits;
    if (fields & EXEMPT) r.exempt = info->exempt;
    for (u32 i = 0; i < TIMES; ++i)
        if (fields & MODTIME << i) copy(r.times[i], info->times[i], 8);
    if (fields & HEADERS) {
        texts[HEADER] = info->header;
        r.units[HEADER] = info->header_units ? info->header_units + 1 : 0;
    }
    Entry *e = build(&r, texts);
    int ok = e ? store(path, e) : fail(NO_MEMORY);
    if (e) free(e);
    free(old);
    return ok;
}
static Lock **lock_of(const u16 *url) {
    Lock **link = &locks;
    while (*link && !same((*link)->url, url)) link = &(*link)->next;
    return link;
}
int WIN(DeleteUrlCacheEntryW, 4) DeleteUrlCacheEntryW(const u16 *url) {
    u16 path[PATH];
    if (!url_ok(url)) return fail(INVALID);
    Entry *e = find(url, path, 0);
    if (!e) return fail(NOT_FOUND);
    enter();
    Lock *held = *lock_of(url);
    if (held) held->doomed = 1; // until its last user is done
    leave();
    int ok = held ? fail(DENIED) : DeleteFileW(path);
    if (ok) remove_local(text_of(e, LOCAL));
    free(e);
    return ok;
}
int WIN(RetrieveUrlCacheEntryFileW, 16) RetrieveUrlCacheEntryFileW(const u16 *url, void *info, u32 *size, u32 reserved) {
    (void)reserved;
    u16 path[PATH];
    u32 bytes[2];
    if (!url_ok(url) || !size) return fail(INVALID);
    Entry *e = find(url, path, 0);
    if (!e) return fail(NOT_FOUND);
    int ok = text_of(e, LOCAL) ? local_size(text_of(e, LOCAL), bytes) : fail(13);
    if (ok) {
        ++e->r.hits;
        GetSystemTimeAsFileTime(e->r.times[ACCESSED]);
        ok = fill(e, info, size);
    }
    if (ok) {
        u32 length = 2 * (units(url) + 1);
        Lock *fresh = malloc(sizeof *fresh + length);
        enter();
        Lock **link = lock_of(url);
        if (!*link && fresh) {
            *fresh = (Lock){0};
            copy(fresh->url, url, length);
            *link = fresh;
            fresh = NULL;
        }
        ok = !!*link;
        if (ok) ++(*link)->count;
        leave();
        if (fresh) free(fresh);
        if (ok) store(path, e); // the time of use is not worth an error
        else fail(NO_MEMORY);
    }
    free(e);
    return ok;
}
int WIN(UnlockUrlCacheEntryFileW, 8) UnlockUrlCacheEntryFileW(const u16 *url, u32 reserved) {
    (void)reserved;
    if (!url_ok(url)) return fail(INVALID);
    enter();
    Lock **link = lock_of(url), *held = *link;
    int last = held && !--held->count, doomed = last && held->doomed;
    if (last) *link = held->next;
    leave();
    if (last) free(held);
    if (!held) return fail(NOT_FOUND);
    if (doomed) DeleteUrlCacheEntryW(url);
    return 1;
}
