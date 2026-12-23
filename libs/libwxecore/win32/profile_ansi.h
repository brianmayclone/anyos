// SPDX-License-Identifier: MIT
// PE32 profile APIs share the UTF-8 file snapshot and atomic replace path.
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

static int ini_space(char ch) { return ch == ' ' || ch == '\t'; }

static u32 ini_string(char *out, u32 cap, const char *p, const char *end) {
    u32 n = 0;
    while (n < cap - 1 && p != end && *p) out[n++] = *p++;
    out[n] = 0;
    return n;
}

static u32 ini_read(const char *section, const char *key, const char *fallback,
                    char *out, u32 cap, const char *path, int entries) {
    if (!out || !cap) return 0;
    int list = !section || !key;
    u32 n = 0, used = 0;
    uintptr_t heap = GetProcessHeap();
    ProfileEdit *e = HeapAlloc(heap, 0, sizeof(*e));
    u16 *part;
    int exists;
    if (e && path && *path && MultiByteToWideChar(0, 0, path, -1, e->directory, PATH_CAP) &&
        !ini_load(e, e->directory, &n, &part, &exists, 0)) {
        const char *p = e->data, *end = p + n;
        if (n >= 3 && !__builtin_memcmp(p, "\xef\xbb\xbf", 3)) p += 3;
        int active = 0;
        while (p < end) {
            const char *start = p;
            while (p < end && *p != '\n' && *p != '\r') ++p;
            const char *stop = p;
            while (p < end && (*p == '\n' || *p == '\r')) ++p;
            while (start < stop && ini_space(*start)) ++start;
            while (start < stop && ini_space(stop[-1])) --stop;
            if (start == stop || *start == ';') continue;
            if (*start == '[') {
                ++start;
                const char *close = start;
                while (close < stop && *close != ']') ++close;
                if (close == stop) continue;
                if (section) {
                    if (active) break;
                    active = ini_match(start, close, section);
                    continue;
                }
                stop = close;
                while (start < stop && ini_space(*start)) ++start;
            } else {
                if (!active) continue;
                const char *eq = start;
                while (eq < stop && *eq != '=') ++eq;
                // Reading a whole section also returns lines without '='.
                if (eq == start || (eq == stop && !entries)) continue;
                if (!list) {
                    if (!ini_match(start, eq, key)) continue;
                    start = eq + 1;
                    while (start < stop && ini_space(*start)) ++start;
                    if (stop - start >= 2 && (*start == '"' || *start == '\'') && stop[-1] == *start) {
                        ++start;
                        --stop;
                    }
                    used = ini_string(out, cap, start, stop);
                    HeapFree(heap, 0, e);
                    return used;
                }
                if (!entries) {
                    stop = eq;
                } else if (eq != stop) {
                    // Compact whitespace around '=' inside our private snapshot.
                    char *dst = (char *)eq;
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
            if ((u32)(stop - start) + 1 >= cap - used) {
                // A truncated list still ends in two NUL bytes if they fit.
                ini_string(out + used, cap - used, start, stop);
                used = cap > 1 ? cap - 2 : 0;
                out[used] = 0;
                if (cap > 1) out[used + 1] = 0;
                HeapFree(heap, 0, e);
                return used;
            }
            used += ini_string(out + used, cap - used, start, stop) + 1;
        }
    }
    if (e) HeapFree(heap, 0, e);
    if (!list && fallback) {
        const char *end = fallback;
        while (*end) ++end;
        while (end > fallback && end[-1] == ' ') --end;
        return ini_string(out, cap, fallback, end);
    }
    out[used] = 0;
    if (list && !used && cap > 1) out[1] = 0;
    return used;
}

u32 WIN(GetPrivateProfileStringA, 24)
GetPrivateProfileStringA(const char *section, const char *key, const char *fallback,
                         char *out, u32 cap, const char *path) {
    return ini_read(section, key, fallback, out, cap, path, 0);
}
u32 WIN(GetPrivateProfileSectionNamesA, 12)
GetPrivateProfileSectionNamesA(char *out, u32 cap, const char *path) {
    return ini_read(NULL, NULL, NULL, out, cap, path, 0);
}
u32 WIN(GetPrivateProfileSectionA, 16)
GetPrivateProfileSectionA(const char *section, char *out, u32 cap, const char *path) {
    return section ? ini_read(section, NULL, NULL, out, cap, path, 1) : 0;
}

static int ini_field(char *dest, const char *src) {
    if (!src) return 0;
    for (int i = 0; i < INI_FIELD; ++i) {
        dest[i] = src[i];
        if (!src[i]) return i + 1;
    }
    return 0;
}

static int ini_write_a(const char *section, const char *key, const char *value,
                       const char *path, const char *lines) {
    if (!section || !path || !*path || (!key && value)) {
        SetLastError(87);
        return 0;
    }
    uintptr_t heap = GetProcessHeap();
    ProfileEdit *e = HeapAlloc(heap, 0, sizeof(*e));
    if (!e) { SetLastError(8); return 0; }
    int sn = ini_field(e->section, section), kn = ini_field(e->key, key);
    int vn = ini_field(e->value, value);
    u32 status = 87;
    if (sn > 1 && (!key || kn > 1) && (!value || vn) &&
        MultiByteToWideChar(0, 0, path, -1, e->directory, PATH_CAP)) {
        if (lines) {
            u32 i = 0;
            while (i < INI_FIELD && lines[i]) {
                while (i < INI_FIELD && lines[i]) ++i;
                ++i;
            }
            if (i >= INI_FIELD) goto done;
            __builtin_memcpy(e->value, lines, i + 1);
            lines = e->value;
        }
        status = ini_commit(e, sn, kn, vn, e->directory, lines);
    }
done:
    HeapFree(heap, 0, e);
    if (status) SetLastError(status);
    return !status;
}

int WIN(WritePrivateProfileStringA, 16)
WritePrivateProfileStringA(const char *section, const char *key, const char *value, const char *path) {
    if (!section && !key && !value) return 0;
    return ini_write_a(section, key, value, path, NULL);
}
int WIN(WritePrivateProfileSectionA, 12)
WritePrivateProfileSectionA(const char *section, const char *lines, const char *path) {
    return ini_write_a(section, NULL, NULL, path, lines);
}

u32 WIN(GetPrivateProfileIntA, 16)
GetPrivateProfileIntA(const char *section, const char *key, u32 fallback, const char *path) {
    char text[64];
    if (!section || !key || !ini_read(section, key, NULL, text, sizeof text, path, 0))
        return fallback;
    const char *p = text;
    while (ini_space(*p)) ++p;
    int negative = *p == '-';
    if (negative || *p == '+') ++p;
    u32 base = 10, value = 0;
    if (*p == '0' && (p[1] == 'x' || p[1] == 'X')) {
        base = 16;
        p += 2;
    }
    for (; *p; ++p) {
        char c = *p | 32;
        u32 digit;
        if (*p >= '0' && *p <= '9') digit = *p - '0';
        else if (c >= 'a' && c <= 'f') digit = c - 'a' + 10;
        else break;
        if (digit >= base) break;
        value = value * base + digit;
    }
    return negative ? 0u - value : value;
}

u32 WIN(GetPrivateProfileIntW, 16)
GetPrivateProfileIntW(const u16 *section, const u16 *key, u32 fallback, const u16 *path) {
    if (!section || !key || !path) return fallback;
    uintptr_t heap = GetProcessHeap();
    char *buf = HeapAlloc(heap, 0, 3 * PATH_CAP);
    if (!buf) return fallback;
    char *k = buf + PATH_CAP, *file = k + PATH_CAP;
    if (WideCharToMultiByte(0, 0, section, -1, buf, PATH_CAP, NULL, NULL) &&
        WideCharToMultiByte(0, 0, key, -1, k, PATH_CAP, NULL, NULL) &&
        WideCharToMultiByte(0, 0, path, -1, file, PATH_CAP, NULL, NULL))
        fallback = GetPrivateProfileIntA(buf, k, fallback, file);
    HeapFree(heap, 0, buf);
    return fallback;
}
