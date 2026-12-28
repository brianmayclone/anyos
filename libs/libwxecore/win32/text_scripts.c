// SPDX-License-Identifier: MIT
// The scripts of a text. Programs use them to notice web addresses that mix
// letters which look the same.
#include "dispatcher.h"
#include "../unicode_script_tables.inc"
typedef uint8_t u8;
enum { COUNT = sizeof script_names / sizeof *script_names, INVALID = 87, SMALL = 122, BAD_FLAGS = 1004 };

static int fail(u32 error) { return SetLastError(error), 0; }
static u32 script_of(u32 c) {
    u32 low = 0, high = sizeof script_ranges / sizeof *script_ranges;
    while (high - low > 1) {
        u32 middle = (low + high) / 2;
        if (script_ranges[middle].from <= c) low = middle;
        else high = middle;
    }
    return script_ranges[low].script;
}
static int length(const u16 *s, int n) {
    if (n >= 0) return n;
    for (n = 0; s[n]; ++n) {}
    return n;
}
int WIN(GetStringScripts, 20) GetStringScripts(u32 flags, const u16 *text, int n, u16 *out, int room) {
    u8 seen[COUNT] = {0};
    if (flags & ~1u) return fail(BAD_FLAGS);
    if (!text || n < -1 || room < 0 || (room && !out)) return fail(INVALID);
    n = length(text, n);
    for (int i = 0; i < n; ++i) {
        u32 c = text[i];
        if (c >= 0xd800 && c < 0xdc00 && i + 1 < n && text[i + 1] >= 0xdc00 && text[i + 1] < 0xe000)
            c = 0x10000 + ((c - 0xd800) << 10) + (text[++i] - 0xdc00);
        u32 script = script_of(c);
        // Signs and accents belong to every script (GSS_ALLOW_INHERITED_COMMON).
        if (flags & 1 || (script != SCRIPT_COMMON && script != SCRIPT_INHERITED)) seen[script] = 1;
    }
    int need = 1;
    for (u32 i = 0; i < COUNT; ++i) need += seen[i] * 5;
    if (!room) return need;
    if (room < need) return fail(SMALL);
    for (u32 i = 0; i < COUNT; ++i) {
        if (!seen[i]) continue;
        for (u32 j = 0; j < 4; ++j) *out++ = (u8)script_names[i][j];
        *out++ = ';';
    }
    *out = 0;
    return need;
}

static int same(const u16 *a, const u16 *b) {
    for (int i = 0; i < 4; ++i)
        if ((a[i] | 32) != (b[i] | 32)) return 0;
    return 1;
}
// Whether each script of the text is one of the language, both as lists such as
// "Hani;Hira;".
int WIN(VerifyScripts, 20) VerifyScripts(u32 flags, const u16 *language, int n, const u16 *text, int m) {
    if (flags & ~1u) return fail(BAD_FLAGS);
    if (!language || !text || n < -1 || m < -1 || !n || !m) return fail(INVALID);
    n = length(language, n), m = length(text, m);
    while (n && !language[n - 1]) --n;
    while (m && !text[m - 1]) --m;
    if (n % 5 || m % 5) return fail(INVALID);
    for (int i = 4; i < n; i += 5) if (language[i] != ';') return fail(INVALID);
    for (int i = 4; i < m; i += 5) if (text[i] != ';') return fail(INVALID);
    SetLastError(0);
    for (int i = 0; i < m; i += 5) {
        int found = flags & 1 && same(text + i, L"Latn"); // VS_ALLOW_LATIN
        for (int j = 0; j < n && !found; j += 5) found = same(text + i, language + j);
        if (!found) return 0;
    }
    return 1;
}
