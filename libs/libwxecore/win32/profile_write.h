// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ INI updates. WXE's narrow code page is UTF-8. Edit
// individual byte ranges so comments and unrelated values remain intact.
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

enum { INI_LIMIT = 1024 * 1024, INI_FIELD = 32768 };
typedef struct {
    u16 path[PATH_CAP], directory[PATH_CAP], temp[260];
    char section[INI_FIELD], key[INI_FIELD], value[INI_FIELD];
    char data[INI_LIMIT];
} ProfileEdit;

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

static int ini_write(uintptr_t out, const char *p, u32 n) {
    while (n) {
        u32 wrote;
        if (!WriteFile(out, p, n, &wrote, NULL) || !wrote || wrote > n)
            return 0;
        p += wrote;
        n -= wrote;
    }
    return 1;
}

static u32 ini_update(ProfileEdit *e, const u16 *section, const u16 *key, const u16 *value, const u16 *path) {
    int sn = WideCharToMultiByte(0, 0, section, -1, e->section, INI_FIELD, NULL, NULL);
    int kn = key ? WideCharToMultiByte(0, 0, key, -1, e->key, INI_FIELD, NULL, NULL) : 0;
    int vn = value ? WideCharToMultiByte(0, 0, value, -1, e->value, INI_FIELD, NULL, NULL) : 0;
    if (sn <= 1 || (key && kn <= 1) || (value && !vn))
        return 87;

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
        if (attrs & 0x11) return 5;
        uintptr_t in = CreateFileW(e->path, 0x80000000u, 1, NULL, 3, 0, 0);
        if (in == UINTPTR_MAX) return copy_error();
        int64_t size;
        int valid = GetFileSizeEx(in, &size) && size >= 0 && size <= INI_LIMIT;
        while (valid && n < size) {
            u32 got;
            valid = ReadFile(in, e->data + n, (u32)size - n, &got, NULL) && got && got <= size - n;
            if (valid) n += got;
        }
        CloseHandle(in);
        if (!valid) return 30;
        // Refuse binary or UTF-16 profiles rather than mixing encodings.
        for (u32 i = 0; i < n; ++i)
            if (!e->data[i]) return 13;
        if (n >= 2 && ((unsigned char)e->data[0] == 255 || (unsigned char)e->data[0] == 254))
            return 13;
    }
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
        return copy_error();
    uintptr_t out = CreateFileW(e->temp, 0x40000000u, 0, NULL, 3, 0, 0);
    u32 error = 0;
    if (out == UINTPTR_MAX)
        error = copy_error();
    else {
        int ok = ini_write(out, e->data, start - e->data);
        if (ok && value) {
            if (start > e->data && start[-1] != '\n' && start[-1] != '\r')
                ok = ini_write(out, "\r\n", 2);
            if (ok && !active)
                ok = ini_write(out, "[", 1) && ini_write(out, e->section, sn - 1) && ini_write(out, "]\r\n", 3);
            ok = ok && ini_write(out, e->key, kn - 1) && ini_write(out, "=", 1) &&
                 ini_write(out, e->value, vn - 1) && ini_write(out, "\r\n", 2);
        }
        ok = ok && ini_write(out, after, end - after);
        if (!CloseHandle(out) || !ok) error = 29;
    }
    if (!error && !MoveFileExW(e->temp, e->path, exists ? 1 : 0))
        error = copy_error();
    if (error) DeleteFileW(e->temp);
    return error;
}

int WIN(WritePrivateProfileStringW, 16)
WritePrivateProfileStringW(const u16 *section, const u16 *key, const u16 *value, const u16 *path) {
    if (!section && !key && !value) return 0; // No cached data to flush.
    if (!section || !path || !*path || (!key && value)) {
        SetLastError(87);
        return 0;
    }
    uintptr_t heap = GetProcessHeap();
    ProfileEdit *edit = HeapAlloc(heap, 0, sizeof(*edit));
    u32 error = edit ? ini_update(edit, section, key, value, path) : 8;
    if (edit) HeapFree(heap, 0, edit);
    if (error) SetLastError(error);
    return !error;
}
