// SPDX-License-Identifier: MIT
// Private profiles (INI files) for both PE formats. A file holds text of the
// ANSI code page or UTF-16 with a byte order mark. Updates keep its encoding
// and edit byte ranges, so comments and unrelated values remain intact.
#include "dispatcher.h"

DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int __stdcall DeleteFileW(const u16 *);
DISPATCH_IMPORT int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
DISPATCH_IMPORT u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT u32 __stdcall GetTempFileNameW(const u16 *, const u16 *, u32, u16 *);
extern u16 wxe_uppercase(u16);

enum { PATH_CAP = 4096, INI_LIMIT = 1024 * 1024, INI_FIELD = 32768 };
enum { PAGE_ANSI = 0, PAGE_UTF8 = 65001 };
typedef struct {
    u32 page; // of data, section, key and value: UTF-8 stands for a UTF-16 file
    uintptr_t out;
    u16 path[PATH_CAP], directory[PATH_CAP], temp[260];
    char section[INI_FIELD], key[INI_FIELD], value[INI_FIELD];
    char data[INI_LIMIT + 2]; // room to end a list
} ProfileEdit;

static u32 failure(void) {
    u32 e = GetLastError();
    return e ? e : 1;
}
static int separator(u16 c) { return c == '\\' || c == '/'; }
static int ini_space(char ch) { return ch == ' ' || ch == '\t'; }

static int ini_match(const char *p, const char *end, const char *name) {
    while (p < end && (*p == ' ' || *p == '\t')) ++p;
    while (p < end && (end[-1] == ' ' || end[-1] == '\t')) --end;
    while (p < end && *name) {
        unsigned a = (unsigned char)*p++, b = (unsigned char)*name++;
        if (a != b && (a >= 128 || b >= 128 || wxe_uppercase(a) != wxe_uppercase(b)))
            return 0;
    }
    return p == end && !*name;
}

// Replace the UTF-16 bytes in data by UTF-8.
static u32 ini_decode(ProfileEdit *e, u32 *length) {
    u32 units = *length / 2 - 1;
    e->page = PAGE_UTF8;
    *length = 0;
    if (!units) return 0;
    uintptr_t heap = GetProcessHeap();
    u16 *wide = HeapAlloc(heap, 0, units * 2);
    if (!wide) return 8;
    __builtin_memcpy(wide, e->data + 2, units * 2);
    int n = WideCharToMultiByte(PAGE_UTF8, 0, wide, (int)units, e->data, INI_LIMIT, NULL, NULL);
    HeapFree(heap, 0, wide);
    if (n <= 0) return 30;
    *length = (u32)n;
    return 0;
}

static u32 ini_load(ProfileEdit *e, const u16 *path, u32 *length, u16 **part_out, int *exists_out, int writing) {
    u32 status;
    e->page = PAGE_ANSI;
    // Relative INI names are resolved in the Windows directory.
    unsigned prefix = 0;
    if (!separator(*path) && path[1] != ':') {
        static const u16 base[] = L"C:\\Windows\\";
        prefix = sizeof(base) / 2 - 1;
        __builtin_memcpy(e->path, base, 2 * prefix);
    }
    do {
        if (prefix == PATH_CAP) return 206;
        e->path[prefix++] = *path;
    } while (*path++);
    u16 *part = NULL;
    u32 count = GetFullPathNameW(e->path, PATH_CAP, e->directory, &part);
    if (!count || count >= PATH_CAP || !part || !*part)
        return 123;

    u32 attrs = GetFileAttributesW(e->path), n = 0;
    int exists = attrs != UINT32_MAX;
    if (exists) {
        if (attrs & (writing ? 0x11 : 0x10)) return 5;
        uintptr_t in = CreateFileW(e->path, 0x80000000u, 1, NULL, 3, 0, 0);
        if (in == UINTPTR_MAX) return failure();
        int64_t size;
        int valid = GetFileSizeEx(in, &size) && size >= 0 && size <= INI_LIMIT;
        while (valid && n < size) {
            u32 got;
            valid = ReadFile(in, e->data + n, (u32)size - n, &got, NULL) && got && got <= size - n;
            if (valid) n += got;
        }
        CloseHandle(in);
        if (!valid) return 30;
        const unsigned char *mark = (const unsigned char *)e->data;
        if (n >= 2 && mark[0] == 0xff && mark[1] == 0xfe) {
            if (n & 1) return 13;
            status = ini_decode(e, &n);
            if (status) return status;
        } else if (n >= 2 && mark[0] == 0xfe && mark[1] == 0xff) {
            return 13;
        }
        // Refuse binary files and UTF-16 without a mark.
        for (u32 i = 0; i < n; ++i)
            if (!e->data[i]) return 13;
    }
    *length = n;
    *part_out = part;
    *exists_out = exists;
    return 0;
}

static int ini_write_bytes(uintptr_t out, const char *p, u32 n) {
    while (n) {
        u32 wrote;
        if (!WriteFile(out, p, n, &wrote, NULL) || !wrote || wrote > n)
            return 0;
        p += wrote;
        n -= wrote;
    }
    return 1;
}

// Pieces end at a line or a field, never inside of a character.
static int ini_write(ProfileEdit *e, const char *p, u32 n) {
    if (!n || e->page == PAGE_ANSI) return ini_write_bytes(e->out, p, n);
    int units = MultiByteToWideChar(e->page, 0, p, (int)n, NULL, 0);
    if (units <= 0) return 0;
    uintptr_t heap = GetProcessHeap();
    u16 *wide = HeapAlloc(heap, 0, (size_t)units * 2);
    if (!wide) return 0;
    int ok = MultiByteToWideChar(e->page, 0, p, (int)n, wide, units) == units &&
             ini_write_bytes(e->out, (const char *)wide, (u32)units * 2);
    HeapFree(heap, 0, wide);
    return ok;
}

// An argument in the encoding of the loaded file. Returns its bytes with the NUL.
static int ini_field(const ProfileEdit *e, const u16 *text, int units, char *out) {
    return text ? WideCharToMultiByte(e->page, 0, text, units, out, INI_FIELD, NULL, NULL) : 0;
}

// A null key selects the entire section. A non-null section payload is
// a validated list of NUL-separated lines, terminated by an empty line.
static u32 ini_commit_locked(ProfileEdit *e, const u16 *path, const u16 *section, const u16 *name,
                             const u16 *text, const u16 *list, int list_units) {
    u32 n;
    u16 *part;
    int exists;
    u32 status = ini_load(e, path, &n, &part, &exists, 1);
    if (status) return status;
    int sn = ini_field(e, section, -1, e->section), kn = ini_field(e, name, -1, e->key);
    int vn = ini_field(e, list ? list : text, list ? list_units : -1, e->value);
    if (sn <= 1 || (name && kn <= 1) || ((text || list) && !vn)) return 87;
    const char *lines = list ? e->value : NULL;
    int key = kn != 0, value = vn != 0;
    char *end = e->data + n, *start = end, *after = end;
    int active = 0;
    char *p = e->data;
    if (n >= 3 && !__builtin_memcmp(p, "\xef\xbb\xbf", 3)) p += 3;
    while (p < end) {
        char *line = p;
        while (p < end && *p != '\r' && *p != '\n') ++p;
        char *limit = p;
        if (p < end && *p == '\r') ++p;
        if (p < end && *p == '\n') ++p;
        char *token = line;
        while (token < limit && (*token == ' ' || *token == '\t')) ++token;
        if (token == limit || *token == ';') continue;
        if (*token == '[') {
            char *close = token + 1;
            while (close < limit && *close != ']') ++close;
            if (close == limit) continue;
            if (active) {
                if (key) start = line;
                after = line;
                break;
            }
            active = ini_match(token + 1, close, e->section);
            if (active && !key) start = line;
        } else if (active && key) {
            char *equals = token;
            while (equals < limit && *equals != '=') ++equals;
            if (equals < limit && ini_match(token, equals, e->key)) {
                start = line;
                after = p;
                break;
            }
        }
    }
    if (!value && start == after) return 0;
    const u16 *temp_prefix = wxe_uppercase(*part) == 'I' ? L"TMP" : L"INI";
    *part = 0;
    if (!GetTempFileNameW(e->directory, temp_prefix, 0, e->temp))
        return failure();
    e->out = CreateFileW(e->temp, 0x40000000u, 0, NULL, 3, 0, 0);
    u32 error = 0;
    if (e->out == UINTPTR_MAX)
        error = failure();
    else {
        int ok = (e->page == PAGE_ANSI || ini_write_bytes(e->out, "\xff\xfe", 2)) &&
                 ini_write(e, e->data, start - e->data);
        if (ok && value) {
            if (start > e->data && start[-1] != '\n' && start[-1] != '\r')
                ok = ini_write(e, "\r\n", 2);
            if (ok && (!active || lines))
                ok = ini_write(e, "[", 1) && ini_write(e, e->section, sn - 1) && ini_write(e, "]\r\n", 3);
            if (lines) {
                // Keep comment lines from a replaced section.
                for (const char *q = start; ok && q < after;) {
                    const char *line = q;
                    while (q < after && (*q == ' ' || *q == '\t')) ++q;
                    int comment = q < after && *q == ';';
                    while (q < after && *q != '\r' && *q != '\n') ++q;
                    if (comment)
                        ok = ini_write(e, line, q - line) && ini_write(e, "\r\n", 2);
                    while (q < after && (*q == '\r' || *q == '\n')) ++q;
                }
                while (ok && *lines) {
                    const char *line = lines;
                    while (*lines) ++lines;
                    ok = ini_write(e, line, lines - line) && ini_write(e, "\r\n", 2);
                    ++lines;
                }
            } else ok = ok && ini_write(e, e->key, kn - 1) && ini_write(e, "=", 1) &&
                 ini_write(e, e->value, vn - 1) && ini_write(e, "\r\n", 2);
        }
        ok = ok && ini_write(e, after, end - after);
        int64_t final_size;
        if (ok && (!GetFileSizeEx(e->out, &final_size) || final_size > INI_LIMIT))
            error = 223; // ERROR_FILE_TOO_LARGE
        if (!CloseHandle(e->out) || !ok) error = 29;
    }
    if (!error && !MoveFileExW(e->temp, e->path, exists ? 1 : 0))
        error = failure();
    if (error) DeleteFileW(e->temp);
    return error;
}

// Serialize read-modify-replace within this process, across both APIs.
static int ini_commit(const u16 *path, const u16 *section, const u16 *key, const u16 *value,
                      const u16 *list, int list_units) {
    static unsigned char busy;
    if (!section || !path || !*path || (!key && value)) {
        SetLastError(87);
        return 0;
    }
    uintptr_t heap = GetProcessHeap();
    ProfileEdit *e = HeapAlloc(heap, 0, sizeof *e);
    u32 error = 8;
    if (e) {
        while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
        error = ini_commit_locked(e, path, section, key, value, list, list_units);
        __atomic_clear(&busy, __ATOMIC_RELEASE);
        HeapFree(heap, 0, e);
    }
    if (error) SetLastError(error);
    return !error;
}

typedef struct { char *text; u32 bytes; } Answer;

// A value, or with a NULL section or key the list of names. `entries` returns
// the lines of a section. The answer lies in e->data, in the encoding e->page.
static Answer ini_find(ProfileEdit *e, const u16 *path, const u16 *section, const u16 *key, int entries) {
    Answer none = {NULL, 0};
    int list = !section || !key, exists, active = 0;
    u32 n;
    u16 *part;
    if (!path || !*path || ini_load(e, path, &n, &part, &exists, 0) ||
        (section && !ini_field(e, section, -1, e->section)) || (key && !ini_field(e, key, -1, e->key)))
        return none;
    char *p = e->data, *end = p + n, *out = p;
    if (n >= 3 && !__builtin_memcmp(p, "\xef\xbb\xbf", 3)) p += 3;
    while (p < end) {
        char *start = p;
        while (p < end && *p != '\n' && *p != '\r') ++p;
        char *stop = p;
        while (p < end && (*p == '\n' || *p == '\r')) ++p;
        while (start < stop && ini_space(*start)) ++start;
        while (start < stop && ini_space(stop[-1])) --stop;
        if (start == stop || *start == ';') continue;
        if (*start == '[') {
            char *close = ++start;
            while (close < stop && *close != ']') ++close;
            if (close == stop) continue;
            if (section) {
                if (active) break;
                active = ini_match(start, close, e->section);
                continue;
            }
            stop = close;
            while (start < stop && ini_space(*start)) ++start;
        } else {
            if (!active) continue;
            char *eq = start;
            while (eq < stop && *eq != '=') ++eq;
            // Reading a whole section also returns lines without '='.
            if (eq == start || (eq == stop && !entries)) continue;
            if (!list) {
                if (!ini_match(start, eq, e->key)) continue;
                start = eq + 1;
                while (start < stop && ini_space(*start)) ++start;
                if (stop - start >= 2 && (*start == '"' || *start == '\'') && stop[-1] == *start) {
                    ++start;
                    --stop;
                }
                return (Answer){start, stop - start};
            }
            if (!entries) {
                stop = eq;
            } else if (eq != stop) {
                // Compact whitespace around '='.
                char *dst = eq;
                while (dst > start && ini_space(dst[-1])) --dst;
                *dst++ = '=';
                ++eq;
                while (eq < stop && ini_space(*eq)) ++eq;
                while (eq < stop) *dst++ = *eq++;
                stop = dst;
            }
        }
        while (start < stop && ini_space(stop[-1])) --stop;
        if (start == stop) continue;
        // The list never passes the line it was read from.
        while (start < stop) *out++ = *start++;
        *out++ = 0;
    }
    return list ? (Answer){e->data, out - e->data} : none;
}

// Copy an answer the way Windows cuts it: room for one NUL after a text and
// for two after a list.
static u32 ini_deliver(const void *text, u32 length, void *out, u32 cap, int wide, int list) {
    u32 unit = 1 + (wide != 0), used = length;
    if (length > cap - 1) used = list ? (cap > 1 ? cap - 2 : 0) : cap - 1;
    __builtin_memcpy(out, text, (size_t)used * unit);
    __builtin_memset((char *)out + (size_t)used * unit, 0, unit * (1 + (list && used + 1 < cap)));
    return used;
}

static u32 ini_query(const u16 *path, const u16 *section, const u16 *key, const void *fallback,
                     void *out, u32 cap, int wide, int entries) {
    if (!out || !cap) return 0;
    int list = !section || !key;
    uintptr_t heap = GetProcessHeap();
    ProfileEdit *e = HeapAlloc(heap, 0, sizeof *e);
    if (!e) {
        ini_deliver(L"", 0, out, cap, wide, list);
        SetLastError(8);
        return 0;
    }
    Answer a = ini_find(e, path, section, key, entries);
    u32 used = 0;
    if (!a.text) {
        const u16 *w = fallback;
        const char *c = fallback;
        u32 n = 0;
        if (!list && fallback) {
            while (wide ? w[n] : c[n]) ++n;
            while (n && (wide ? w[n - 1] : (u16)c[n - 1]) == ' ') --n;
        }
        used = ini_deliver(n ? fallback : L"", n, out, cap, wide, list);
    } else if (!a.bytes || (!wide && e->page == PAGE_ANSI)) {
        used = ini_deliver(a.text, a.bytes, out, cap, wide, list);
    } else {
        // At most one UTF-16 unit for each byte, and three bytes for each unit.
        u16 *text = HeapAlloc(heap, 0, (size_t)a.bytes * (wide ? 2 : 5));
        int units = text ? MultiByteToWideChar(e->page, 0, a.text, (int)a.bytes, text, (int)a.bytes) : 0;
        if (units < 0) units = 0;
        if (wide || !units) {
            used = ini_deliver(text ? text : L"", (u32)units, out, cap, wide, list);
        } else {
            char *ansi = (char *)(text + a.bytes);
            int n = WideCharToMultiByte(PAGE_ANSI, 0, text, units, ansi, (int)a.bytes * 3, NULL, NULL);
            used = ini_deliver(ansi, n > 0 ? (u32)n : 0, out, cap, 0, list);
        }
        if (text) HeapFree(heap, 0, text);
    }
    HeapFree(heap, 0, e);
    return used;
}

static u32 ini_integer(const u16 *path, const u16 *section, const u16 *key, u32 fallback) {
    if (!section || !key) return fallback;
    uintptr_t heap = GetProcessHeap();
    ProfileEdit *e = HeapAlloc(heap, 0, sizeof *e);
    if (!e) return fallback;
    Answer a = ini_find(e, path, section, key, 0);
    if (a.text && a.bytes) {
        const char *p = a.text, *end = p + a.bytes;
        while (p < end && ini_space(*p)) ++p;
        int negative = p < end && *p == '-';
        if (negative || (p < end && *p == '+')) ++p;
        u32 base = 10, value = 0;
        if (end - p >= 2 && *p == '0' && (p[1] | 32) == 'x') {
            base = 16;
            p += 2;
        }
        for (; p < end; ++p) {
            char c = *p | 32;
            u32 digit = *p >= '0' && *p <= '9' ? (u32)(*p - '0') : c >= 'a' && c <= 'f' ? (u32)(c - 'a' + 10) : 16;
            if (digit >= base) break;
            value = value * base + digit;
        }
        fallback = negative ? 0u - value : value;
    }
    HeapFree(heap, 0, e);
    return fallback;
}

// UTF-16 copies of the names in an ANSI call.
typedef struct { u16 *section, *key, *value, *path; } Names;
static int names_open(Names *n, const char *section, const char *key, const char *value, const char *path) {
    const char *const source[4] = {section, key, value, path};
    u16 *dest[4] = {NULL};
    uintptr_t heap = GetProcessHeap();
    int ok = 1;
    for (int i = 0; i < 4 && ok; ++i) {
        if (!source[i]) continue;
        int units = MultiByteToWideChar(PAGE_ANSI, 0, source[i], -1, NULL, 0);
        dest[i] = units > 0 ? HeapAlloc(heap, 0, (size_t)units * 2) : NULL;
        ok = dest[i] && MultiByteToWideChar(PAGE_ANSI, 0, source[i], -1, dest[i], units) == units;
    }
    *n = (Names){dest[0], dest[1], dest[2], dest[3]};
    return ok;
}
static void names_close(Names *n) {
    uintptr_t heap = GetProcessHeap();
    if (n->section) HeapFree(heap, 0, n->section);
    if (n->key) HeapFree(heap, 0, n->key);
    if (n->value) HeapFree(heap, 0, n->value);
    if (n->path) HeapFree(heap, 0, n->path);
}

static u32 ini_query_a(const char *section, const char *key, const char *fallback,
                       char *out, u32 cap, const char *path, int entries) {
    Names n;
    int ok = names_open(&n, section, key, NULL, path);
    u32 used = ini_query(ok ? n.path : NULL, n.section, n.key, fallback, out, cap, 0, entries);
    names_close(&n);
    return used;
}

u32 WIN(GetPrivateProfileStringA, 24)
GetPrivateProfileStringA(const char *section, const char *key, const char *fallback,
                         char *out, u32 cap, const char *path) {
    return ini_query_a(section, key, fallback, out, cap, path, 0);
}
u32 WIN(GetPrivateProfileSectionNamesA, 12)
GetPrivateProfileSectionNamesA(char *out, u32 cap, const char *path) {
    return ini_query_a(NULL, NULL, NULL, out, cap, path, 0);
}
u32 WIN(GetPrivateProfileSectionA, 16)
GetPrivateProfileSectionA(const char *section, char *out, u32 cap, const char *path) {
    return section ? ini_query_a(section, NULL, NULL, out, cap, path, 1) : 0;
}
u32 WIN(GetPrivateProfileStringW, 24)
GetPrivateProfileStringW(const u16 *section, const u16 *key, const u16 *fallback, u16 *out, u32 cap, const u16 *path) {
    return ini_query(path, section, key, fallback, out, cap, 1, 0);
}
u32 WIN(GetPrivateProfileSectionNamesW, 12)
GetPrivateProfileSectionNamesW(u16 *out, u32 cap, const u16 *path) {
    return ini_query(path, NULL, NULL, NULL, out, cap, 1, 0);
}
u32 WIN(GetPrivateProfileSectionW, 16)
GetPrivateProfileSectionW(const u16 *section, u16 *out, u32 cap, const u16 *path) {
    return section ? ini_query(path, section, NULL, NULL, out, cap, 1, 1) : 0;
}
u32 WIN(GetPrivateProfileIntW, 16)
GetPrivateProfileIntW(const u16 *section, const u16 *key, u32 fallback, const u16 *path) {
    return ini_integer(path, section, key, fallback);
}
u32 WIN(GetPrivateProfileIntA, 16)
GetPrivateProfileIntA(const char *section, const char *key, u32 fallback, const char *path) {
    Names n;
    if (names_open(&n, section, key, NULL, path)) fallback = ini_integer(n.path, n.section, n.key, fallback);
    names_close(&n);
    return fallback;
}

int WIN(WritePrivateProfileStringW, 16)
WritePrivateProfileStringW(const u16 *section, const u16 *key, const u16 *value, const u16 *path) {
    if (!section && !key && !value) return 0; // No cached data to flush.
    return ini_commit(path, section, key, value, NULL, 0);
}
int WIN(WritePrivateProfileStringA, 16)
WritePrivateProfileStringA(const char *section, const char *key, const char *value, const char *path) {
    if (!section && !key && !value) return 0;
    Names n;
    int ok = names_open(&n, section, key, value, path);
    if (ok) ok = ini_commit(n.path, n.section, n.key, n.value, NULL, 0);
    else SetLastError(8);
    names_close(&n);
    return ok;
}
int WIN(WritePrivateProfileSectionA, 12)
WritePrivateProfileSectionA(const char *section, const char *lines, const char *path) {
    int bytes = 0, units, ok = 0;
    if (lines) {
        while (lines[bytes]) {
            while (lines[bytes]) if (++bytes >= INI_FIELD) return SetLastError(87), 0;
            ++bytes;
        }
        ++bytes;
    }
    Names n;
    if (names_open(&n, section, NULL, NULL, path)) {
        u16 *list = NULL;
        uintptr_t heap = GetProcessHeap();
        if (lines) {
            units = MultiByteToWideChar(PAGE_ANSI, 0, lines, bytes, NULL, 0);
            list = units > 0 ? HeapAlloc(heap, 0, (size_t)units * 2) : NULL;
            if (list) ok = MultiByteToWideChar(PAGE_ANSI, 0, lines, bytes, list, units) == units;
        }
        if (!lines || ok) ok = ini_commit(n.path, n.section, NULL, NULL, list, lines ? units : 0);
        else SetLastError(8);
        if (list) HeapFree(heap, 0, list);
    } else SetLastError(8);
    names_close(&n);
    return ok;
}
