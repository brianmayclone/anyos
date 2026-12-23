// SPDX-License-Identifier: MIT
// Use the same locale and process stores as the UTF-16 entry points.
#ifdef _M_IX86
#define QUERY_IMPORT
extern void *malloc(size_t);
extern void free(void *);
#define query_alloc malloc
#define query_free free
#else
#define QUERY_IMPORT __declspec(dllimport)
QUERY_IMPORT uintptr_t GetProcessHeap(void);
QUERY_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
QUERY_IMPORT int HeapFree(uintptr_t, u32, void *);
static void *query_alloc(size_t bytes) { return HeapAlloc(GetProcessHeap(), 0, bytes); }
static void query_free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif
QUERY_IMPORT u32 __stdcall GetLastError(void);
QUERY_IMPORT u32 __stdcall GetEnvironmentVariableW(const u16 *, u16 *, u32);
QUERY_IMPORT u32 __stdcall GetTempPathW(u32, u16 *);
QUERY_IMPORT u32 __stdcall GetTempFileNameW(const u16 *, const u16 *, u32, u16 *);
QUERY_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int,
                                               const char *, int *);
#undef QUERY_IMPORT

#ifdef _M_IX86
int __stdcall GetLocaleInfoA(u32, u32, char *, int);
// The language of a version resource, or a neutral name for an unknown one.
u32 WIN(VerLanguageNameA, 12) VerLanguageNameA(u32 language, char *out, u32 cap) {
    static const char neutral[] = "Language Neutral";
    char text[128];
    int n = GetLocaleInfoA(language, 2, text, 128); // LOCALE_SLANGUAGE
    const char *from = n > 1 ? text : neutral;
    n = n > 1 ? n - 1 : (int)sizeof neutral - 1;
    if (!out || !cap) return n;
    u32 copied = (u32)n < cap ? (u32)n : cap - 1;
    __builtin_memcpy(out, from, copied);
    out[copied] = 0;
    return n;
}
#endif

int WIN(GetLocaleInfoA, 16) GetLocaleInfoA(u32 id, u32 type, char *out, int cap) {
    if (cap < 0 || (cap && !out)) {
        SetLastError(87);
        return 0;
    }
    u16 text[128];
    int units = locale_info(id, type, text, 128);
    if (!units) return 0;
    if (type & 0x20000000) { // LOCALE_RETURN_NUMBER returns a DWORD in both ABIs.
        if (cap && cap < 4) {
            SetLastError(122);
            return 0;
        }
        if (cap) __builtin_memcpy(out, text, 4);
        return 4;
    }
    // Existing locale data supplies CP1252 strings or ASCII locale names.
    u32 page = type & 0x40000000 ? 0 : 1252;
    int bytes = WideCharToMultiByte(page, 0, text, units, NULL, 0, NULL, NULL);
    if (!cap || !bytes) return bytes;
    if (cap < bytes) {
        SetLastError(122);
        return 0;
    }
    return WideCharToMultiByte(page, 0, text, units, out, bytes, NULL, NULL);
}

// For environment and path queries the required capacity includes the
// terminator, but a successful write returns only the payload byte count.
static u32 query_string(const u16 *text, char *out, u32 cap) {
    int bytes = WideCharToMultiByte(0, 0, text, -1, NULL, 0, NULL, NULL);
    if (!bytes || cap < (u32)bytes) return bytes;
    if (!out) {
        SetLastError(87);
        return 0;
    }
    return WideCharToMultiByte(0, 0, text, -1, out, bytes, NULL, NULL) ? bytes - 1 : 0;
}

#ifdef _M_X64
__declspec(dllimport) u32 GetCurrentDirectoryW(u32, u16 *);
__declspec(dllimport) int CreateDirectoryW(const u16 *, const void *);
u32 WIN(GetCurrentDirectoryA, 8) GetCurrentDirectoryA(u32 cap, char *out) {
    u16 path[1024];
    u32 units = GetCurrentDirectoryW(1024, path);
    if (!units || units >= 1024) return 0;
    return query_string(path, out, cap);
}

#else
u32 __stdcall ExpandEnvironmentStringsW(const u16 *, u16 *, u32);
u32 WIN(ExpandEnvironmentStringsA, 12) ExpandEnvironmentStringsA(const char *src, char *out, u32 cap) {
    int units = MultiByteToWideChar(0, 0, src, -1, NULL, 0);
    if (units <= 0) return 0;
    u16 *input = query_alloc(units * sizeof(u16));
    u16 *expanded = NULL;
    u32 result = 0;
    if (!input) {
        SetLastError(8);
        return 0;
    }
    if (!MultiByteToWideChar(0, 0, src, -1, input, units)) goto done;
    u32 need = ExpandEnvironmentStringsW(input, NULL, 0);
    if (!need || need > 0x7fffffff) goto done;
    expanded = query_alloc(need * sizeof(u16));
    if (!expanded) {
        SetLastError(8);
        goto done;
    }
    // A concurrent environment change can invalidate the size query.
    u32 actual = ExpandEnvironmentStringsW(input, expanded, need);
    if (!actual || actual > need) {
        SetLastError(actual ? 122 : 87);
        goto done;
    }
    int bytes = WideCharToMultiByte(0, 0, expanded, actual, NULL, 0, NULL, NULL);
    if (bytes > 0) {
        result = bytes;
        if (out && cap >= result)
            result = WideCharToMultiByte(0, 0, expanded, actual, out, bytes, NULL, NULL);
    }
done:
    if (expanded) query_free(expanded);
    query_free(input);
    return result;
}

int __stdcall CreateDirectoryW(const u16 *, const void *);
#endif

int WIN(CreateDirectoryA, 8) CreateDirectoryA(const char *path, const void *security) {
    u16 wide[1024];
    if (!path) {
        SetLastError(87);
        return 0;
    }
    if (!MultiByteToWideChar(0, 0, path, -1, wide, 1024)) return 0;
    return CreateDirectoryW(wide, security);
}

u32 WIN(GetTempPathA, 8) GetTempPathA(u32 cap, char *out) {
    u16 path[261];
    u32 units = GetTempPathW(261, path);
    if (!units || units >= 261) return 0;
    return query_string(path, out, cap);
}

u32 WIN(GetTempFileNameA, 16) GetTempFileNameA(const char *dir, const char *prefix,
                                                 u32 unique, char *out) {
    if (!dir || !out) {
        SetLastError(87);
        return 0;
    }
    u16 path[260], stem[4] = {0}, name[260];
    if (!MultiByteToWideChar(0, 0, dir, -1, path, 260)) return 0;
    // WXE's ANSI page is single-byte. Only three prefix characters
    // are significant, even for an arbitrarily long input string.
    int n = 0;
    while (prefix && n < 3 && prefix[n]) n++;
    if (n && !MultiByteToWideChar(0, 0, prefix, n, stem, 3)) return 0;
    u32 id = GetTempFileNameW(path, stem, unique, name);
    if (!id || !WideCharToMultiByte(0, 0, name, -1, out, 260, NULL, NULL)) return 0;
    return id;
}

u32 WIN(GetEnvironmentVariableA, 12) GetEnvironmentVariableA(const char *name, char *out, u32 cap) {
    if (!name || (cap && !out)) {
        SetLastError(87);
        return 0;
    }
    int count = MultiByteToWideChar(0, 0, name, -1, NULL, 0);
    if (!count) return 0;
    if (count > 32768) {
        SetLastError(206);
        return 0;
    }
    u16 *key = query_alloc(2 * count);
    if (!key) {
        SetLastError(8);
        return 0;
    }
    u16 *value = NULL;
    u32 result = 0;
    if (MultiByteToWideChar(0, 0, name, -1, key, count)) {
        u32 units = GetEnvironmentVariableW(key, NULL, 0);
        if (units > 32768) SetLastError(206);
        else if (units) {
            value = query_alloc(2 * units);
            if (!value) SetLastError(8);
            else {
                u32 n = GetEnvironmentVariableW(key, value, units);
                if (n >= units) SetLastError(122);
                else if (n || !GetLastError()) result = query_string(value, out, cap);
            }
        }
    }
    u32 error = GetLastError();
    if (value) query_free(value);
    query_free(key);
    SetLastError(error);
    return result;
}
