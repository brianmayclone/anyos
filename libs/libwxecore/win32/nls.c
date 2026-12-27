// SPDX-License-Identifier: MIT
// One-to-one UTF-16 mappings. Unsupported sort keys and linguistic
// transformations must not silently produce a different collation.
#ifdef _M_IX86
#include "runtime.h"
#else
#include <stdint.h>
#include <stddef.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
#define WIN(name, bytes) __declspec(dllexport)
#define CRT __declspec(dllexport)
__declspec(dllimport) void SetLastError(u32);
#include "codepage_info.h"
#endif
extern int __stdcall GetVersionExW(u32 *);

#define BOUNDED_COPY(T, S) \
    WIN(lstrcpyn##S, 12) T *lstrcpyn##S(T *out, const T *src, int count) { \
        if (!out || !src || count <= 0) return NULL; \
        int n = 0; \
        while (n < count - 1 && src[n]) { out[n] = src[n]; ++n; } \
        out[n] = 0; \
        return out; \
    }
BOUNDED_COPY(char, A)
BOUNDED_COPY(u16, W)
#undef BOUNDED_COPY

#define LEGACY_STRINGS(T, S) \
    WIN(lstrcpy##S, 8) T *lstrcpy##S(T *out, const T *src) { \
        return lstrcpyn##S(out, src, INT32_MAX); \
    } \
    WIN(lstrcat##S, 8) T *lstrcat##S(T *out, const T *src) { \
        if (!out || !src) return NULL; \
        T *end = out; \
        while (*end) ++end; \
        lstrcpy##S(end, src); \
        return out; \
    }
LEGACY_STRINGS(char, A)
LEGACY_STRINGS(u16, W)
#undef LEGACY_STRINGS

int WIN(lstrlenA, 4) lstrlenA(const char *s) {
    if (!s)
        return 0;
    const char *end = s;
    while (*end)
        ++end;
    return (int)(end - s);
}
int WIN(lstrlenW, 4) lstrlenW(const u16 *s) {
    if (!s)
        return 0;
    const u16 *end = s;
    while (*end)
        ++end;
    return (int)(end - s);
}

uint64_t WIN(VerSetConditionMask, 16) VerSetConditionMask(uint64_t old, u32 type, u8 op) {
    for (unsigned i = 0; i < 8; i++)
        if (type == (1u << i))
            return old | ((op & 7u) << (3 * i));
    return old;
}
static int compare(u32 a, u32 b, unsigned op) {
    switch (op) {
    case 1:
        return a == b;
    case 2:
        return a > b;
    case 3:
        return a >= b;
    case 4:
        return a < b;
    case 5:
        return a <= b;
    default:
        return 0;
    }
}
static u32 component(const u32 *v, u32 part) {
    switch (part) {
    case 0:
        return v[2];
    case 1:
        return v[1];
    case 2:
        return v[3];
    case 3:
        return v[4];
    case 4:
        return v[69] >> 16;
    case 5:
        return v[69] & 0xffff;
    case 6:
        return v[70] & 0xffff;
    default:
        return (v[70] >> 16) & 255;
    }
}
// Compares with the version in current. Returns 0, 87 or 1150.
static u32 verify_version(const u32 *current, const u32 *other, u32 fields, uint64_t mask) {
    static const u8 order[] = {1, 0, 5, 4, 2, 3, 6, 7};
    unsigned op = 0;
    int done = 0;
    for (unsigned i = 0; i < 8; i++) {
        unsigned part = order[i];
        if (!(fields & (1u << part)))
            continue;
        u32 a = component(current, part), b = component(other, part);
        unsigned test = ((u32)mask >> (3 * part)) & 7;
        if (part == 6) {
            if ((test == 6 && (a & b) == b) || (test == 7 && (!b || (a & b))))
                continue;
            goto mismatch;
        }
        if (!test || test > 5) return 87;
        if (i < 4) {
            if (done)
                continue;
            if (!op || op == 1)
                op = test;
            if (a == b)
                continue;
            done = 1;
            test = op;
        }
        if (!compare(a, b, test))
            goto mismatch;
    }
    if (done || (op != 2 && op != 4))
        return 0;
mismatch:
    return 1150;
}

int WIN(VerifyVersionInfoW, 16) VerifyVersionInfoW(const u32 *other, u32 fields, uint64_t mask) {
    u32 current[71] = {sizeof(current)};
    int valid = other && *other == sizeof(current) && fields && fields <= 255 && GetVersionExW(current);
    u32 error = valid ? verify_version(current, other, fields, mask) : 87;
    if (error) SetLastError(error);
    return !error;
}

// Unlike the function above this one ignores what the program's manifest says.
#ifdef _M_IX86
u32 __stdcall RtlGetVersion(u32 *);
#else
__declspec(dllimport) u32 RtlGetVersion(u32 *);
#endif
u32 WIN(RtlVerifyVersionInfo, 16) RtlVerifyVersionInfo(const u32 *other, u32 fields, uint64_t mask) {
    u32 current[71] = {sizeof(current)};
    int valid = other && *other == sizeof(current) && fields && fields <= 255 && !RtlGetVersion(current);
    u32 error = valid ? verify_version(current, other, fields, mask) : 87;
    return !error ? 0 : error == 1150 ? 0xc0000059u : 0xc000000du;
}

int WIN(VerifyVersionInfoA, 16) VerifyVersionInfoA(const u32 *other, u32 fields, uint64_t mask) {
    if (!other || *other != 156) {
        SetLastError(87);
        return 0;
    }
    // The UTF-16 CSD string is twice as large. Version predicates use
    // the numeric header and service-pack, suite and product fields only.
    u32 wide[71] = {0};
    wide[0] = sizeof wide;
    __builtin_memcpy(wide + 1, other + 1, 16);
    __builtin_memcpy(wide + 69, other + 37, 8);
    return VerifyVersionInfoW(wide, fields, mask);
}

// Keep system defaults independent of the current user's format and UI.
static u16 user_language(int ui);
u16 WIN(GetSystemDefaultLangID, 0) GetSystemDefaultLangID(void) { return 0x409; }
u16 WIN(GetUserDefaultLangID, 0) GetUserDefaultLangID(void) { return user_language(0); }
u16 WIN(GetSystemDefaultUILanguage, 0) GetSystemDefaultUILanguage(void) { return 0x409; }
u16 WIN(GetUserDefaultUILanguage, 0) GetUserDefaultUILanguage(void) { return user_language(1); }
u32 WIN(GetUserDefaultLCID, 0) GetUserDefaultLCID(void) { return user_language(0); }
u32 WIN(ConvertDefaultLocale, 4) ConvertDefaultLocale(u32 locale) {
    return !locale || locale == 0x400 || locale == 0x800 ? GetUserDefaultLCID() : locale;
}
u32 WIN(GetSystemDefaultLCID, 0) GetSystemDefaultLCID(void) { return 0x409; }

static const struct {
    u16 id;
    const u16 *name;
} locales[] = {{0x7f, L""},       {0x409, L"en-US"}, {0x809, L"en-GB"}, {0xc09, L"en-AU"}, {0x1009, L"en-CA"},
               {0x407, L"de-DE"}, {0x807, L"de-CH"}, {0xc07, L"de-AT"}, {0x40c, L"fr-FR"}, {0xc0c, L"fr-CA"},
               {0x410, L"it-IT"}, {0xc0a, L"es-ES"}, {0x80a, L"es-MX"}, {0x413, L"nl-NL"}, {0x415, L"pl-PL"},
               {0x416, L"pt-BR"}, {0x816, L"pt-PT"}, {0x419, L"ru-RU"}, {0x411, L"ja-JP"}, {0x412, L"ko-KR"},
               {0x804, L"zh-CN"}, {0x404, L"zh-TW"}, {0x41d, L"sv-SE"}, {0x406, L"da-DK"}, {0x41f, L"tr-TR"},
               {0x405, L"cs-CZ"}};
// Chinese has neutral locales for both scripts between the language and its
// regions, and its own identifiers for all of them.
static const struct { u16 id, region; const u16 *name, *parent; } scripts[] = {
    {0x7804, 0x804, L"zh", L""}, {4, 0x804, L"zh-Hans", L"zh"}, {0x7c04, 0x404, L"zh-Hant", L"zh"}};
enum { SCRIPTS = sizeof scripts / sizeof *scripts };
static int same_name(const u16 *a, const u16 *b) {
    int n = 0;
    while (a[n] && (a[n] == b[n] || ((a[n] | 32) >= 'a' && (a[n] | 32) <= 'z' && (a[n] | 32) == (b[n] | 32)))) n++;
    return !a[n] && !b[n];
}
static int locale_copy(const u16 *name, int n, u16 *out, int cap) {
    if (cap < 0 || (cap && !out)) {
        SetLastError(87);
        return 0;
    }
    if (!cap)
        return n + 1;
    if (cap <= n) {
        SetLastError(122);
        return 0;
    }
    for (int i = 0; i < n; i++)
        out[i] = name[i];
    out[n] = 0;
    return n + 1;
}
int WIN(LCIDToLocaleName, 16) LCIDToLocaleName(u32 id, u16 *out, int cap, u32 flags) {
    if (flags & ~0x08000000u) {
        SetLastError(1004);
        return 0;
    }
    if (id == 0x400 || id == 0x800 || id == 0)
        id = id == 0x800 ? 0x409 : user_language(0);
    for (unsigned i = 0; i < SCRIPTS; i++) {
        if (id != scripts[i].id) continue;
        if (flags) return locale_copy(scripts[i].name, i ? 7 : 2, out, cap);
        id = scripts[i].region;
        break;
    }
    for (unsigned i = 0; i < sizeof locales / sizeof locales[0]; i++) {
        if (id == locales[i].id)
            return locale_copy(locales[i].name, id == 0x7f ? 0 : 5, out, cap);
        if (id < 0x400 && id == (locales[i].id & 0x3ff))
            return locale_copy(locales[i].name, flags ? 2 : 5, out, cap);
    }
    SetLastError(87);
    return 0;
}
u32 WIN(LocaleNameToLCID, 8) LocaleNameToLCID(const u16 *name, u32 flags) {
    if (flags & ~0x08000000u) {
        SetLastError(1004);
        return 0;
    }
    if (!name)
        return user_language(0);
    for (unsigned i = 0; i < SCRIPTS; i++)
        if (same_name(name, scripts[i].name))
            return flags ? scripts[i].id : scripts[i].region;
    for (unsigned i = 0; i < sizeof locales / sizeof locales[0]; i++) {
        const u16 *a = locales[i].name;
        int n = 0;
        while (
            name[n] && a[n] &&
            (a[n] == name[n] || ((a[n] | 32) >= 'a' && (a[n] | 32) <= 'z' && (a[n] | 32) == (name[n] | 32))))
            n++;
        if (!name[n] && (!a[n] || (n == 2 && a[n] == '-')))
            return n == 2 && flags ? locales[i].id & 0x3ff : locales[i].id;
    }
    SetLastError(87);
    return 0;
}
int WIN(GetSystemDefaultLocaleName, 8) GetSystemDefaultLocaleName(u16 *out, int n) {
    return LCIDToLocaleName(0x800, out, n, 0);
}
int WIN(GetUserDefaultLocaleName, 8) GetUserDefaultLocaleName(u16 *out, int n) {
    return LCIDToLocaleName(0x400, out, n, 0);
}
long __stdcall RegGetValueW(uintptr_t, const u16 *, const u16 *, u32, u32 *, void *, u32 *);
#ifdef _M_IX86
u32 __stdcall GetLastError(void);
#else
__declspec(dllimport) u32 GetLastError(void);
#endif
#ifdef _M_IX86
#define WxeDesktopLanguage() wxe_call(0x322, 0, 0, 0, 0)
#else
__declspec(dllimport) u32 WxeDesktopLanguage(void);
#endif
static u16 user_language(int ui) {
    u32 error = GetLastError();
    u16 name[128];
    u32 bytes = sizeof(name);
    // Select the first supported UI preference in the user's multi-string.
    long status = RegGetValueW(0x80000001u,
        ui ? L"Control Panel\\Desktop" : L"Control Panel\\International",
        ui ? L"PreferredUILanguages" : L"LocaleName", ui ? 32 : 2, NULL, name, &bytes);
    u16 id = 0;
    if (!status && bytes && bytes <= sizeof(name) && !(bytes & 1)) {
        name[bytes / 2 - 1] = 0;
        for (u32 i = 0; i < bytes / 2 && name[i]; ++i) {
            u32 candidate = LocaleNameToLCID(name + i, 0);
            if (candidate && candidate != 0x7f) {
                id = (u16)candidate;
                break;
            }
            while (name[i])
                ++i;
        }
    }
    SetLastError(error);
    if (id) return id;
    // Without a choice for Windows programs the one for the desktop counts.
    // Formats need the data of the region, see locale_regions.h.
    id = (u16)WxeDesktopLanguage();
    return ui || id == 0x407 ? id : 0x409;
}

static int preferred(u16 id, u32 flags, u32 *count, u16 *out, u32 *size) {
    if (!count || !size || (!out && *size)) {
        SetLastError(87);
        return 0;
    }
    if (flags && flags != 4 && flags != 8) {
        SetLastError(1004);
        return 0;
    }
    u16 s[7];
    if (flags == 4) {
        for (unsigned i = 0; i < 4; ++i)
            s[i] = L"0123456789ABCDEF"[(id >> (12 - 4 * i)) & 15];
        s[4] = s[5] = 0;
    } else {
        if (!LCIDToLocaleName(id, s, 6, 0))
            return 0;
        s[6] = 0;
    }
    u32 need = flags == 4 ? 6 : 7, cap = *size;
    *count = 1;
    *size = need;
    if (!out)
        return 1;
    if (cap < need) {
        SetLastError(122);
        return 0;
    }
    for (u32 i = 0; i < need; i++)
        out[i] = s[i];
    return 1;
}
#ifdef _M_IX86
u32 __stdcall FlsAlloc(void (__stdcall *)(void *));
int __stdcall FlsFree(u32);
void *__stdcall FlsGetValue(u32);
int __stdcall FlsSetValue(u32, void *);
#else
__declspec(dllimport) u32 FlsAlloc(void (*)(void *));
__declspec(dllimport) int FlsFree(u32);
__declspec(dllimport) void *FlsGetValue(u32);
__declspec(dllimport) int FlsSetValue(u32, void *);
#endif

// Keep thread locale independent of the UI language preference list.
static u32 locale_slot = UINT32_MAX;
u32 WIN(GetThreadLocale, 0) GetThreadLocale(void) {
    u32 saved = GetLastError();
    u32 slot = __atomic_load_n(&locale_slot, __ATOMIC_ACQUIRE);
    u32 id = slot == UINT32_MAX ? 0 : (u32)(uintptr_t)FlsGetValue(slot);
    SetLastError(saved);
    return id ? id : user_language(0);
}

int WIN(SetThreadLocale, 4) SetThreadLocale(u32 id) {
    u32 saved = GetLastError();
    if (id == 0x400) id = user_language(0);
    if (id == 0x800) id = GetSystemDefaultLangID();
    if ((id < 0x400 && id != 0x7f) || !LCIDToLocaleName(id, NULL, 0, 0)) {
        SetLastError(87);
        return 0;
    }
    u32 slot = __atomic_load_n(&locale_slot, __ATOMIC_ACQUIRE);
    if (slot == UINT32_MAX) {
        u32 fresh = FlsAlloc(NULL);
        if (fresh == UINT32_MAX) return 0;
        if (__atomic_compare_exchange_n(&locale_slot, &slot, fresh, 0,
                                         __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            slot = fresh;
        else FlsFree(fresh);
    }
    if (!FlsSetValue(slot, (void *)(uintptr_t)id)) return 0;
    SetLastError(saved);
    return 1;
}

// Store up to five preference indices in a thread's FLS value. Index 0
// is the invariant locale, never a UI language, and terminates the list.
static u32 mui_slot = UINT32_MAX;
enum { MUI_BITS = sizeof(uintptr_t) == 4 ? 6 : 8, MUI_MASK = (1 << MUI_BITS) - 1 };
_Static_assert(sizeof locales / sizeof locales[0] <= MUI_MASK + 1, "MUI index width");

static u32 mui_index(u32 id) {
    for (u32 i = 1; i < sizeof locales / sizeof locales[0]; ++i)
        if (locales[i].id == id) return i;
    return 0;
}
static uintptr_t mui_preferences(void) {
    u32 slot = __atomic_load_n(&mui_slot, __ATOMIC_ACQUIRE);
    return slot == UINT32_MAX ? 0 : (uintptr_t)FlsGetValue(slot);
}
static int mui_prefer(uintptr_t packed) {
    u32 slot = __atomic_load_n(&mui_slot, __ATOMIC_ACQUIRE);
    if (slot == UINT32_MAX && packed) {
        u32 fresh = FlsAlloc(NULL);
        if (fresh == UINT32_MAX) return 0;
        if (__atomic_compare_exchange_n(&mui_slot, &slot, fresh, 0,
                                         __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            slot = fresh;
        else FlsFree(fresh);
    }
    return slot == UINT32_MAX || FlsSetValue(slot, (void *)packed);
}
u16 WIN(GetThreadUILanguage, 0) GetThreadUILanguage(void) {
    u32 saved = GetLastError(), index = mui_preferences() & MUI_MASK;
    SetLastError(saved);
    return index && index < sizeof locales / sizeof locales[0] ? locales[index].id : user_language(1);
}
// Zero asks for a language that a console can show, which is any here.
u16 WIN(SetThreadUILanguage, 4) SetThreadUILanguage(u32 id) {
    u32 saved = GetLastError(), index = mui_index((u16)id);
    if (!(u16)id) return GetThreadUILanguage();
    if (!index) {
        SetLastError(87);
        return 0;
    }
    if (!mui_prefer(index)) return 0;
    SetLastError(saved);
    return (u16)id;
}

static u32 mui_hex(const u16 *s) {
    u32 id = 0;
    for (unsigned i = 0; i < 4; ++i) {
        unsigned c = s[i];
        if (c >= '0' && c <= '9') id = 16 * id + c - '0';
        else if ((c | 32) >= 'a' && (c | 32) <= 'f') id = 16 * id + (c | 32) - 'a' + 10;
        else return 0;
    }
    return s[4] ? 0 : id;
}

int WIN(SetThreadPreferredUILanguages, 12)
SetThreadPreferredUILanguages(u32 flags, const u16 *names, u32 *count) {
    if (flags == 1 && !names && !count) return 1; // MUI_RESET_FILTERS
    if (flags && flags != 4 && flags != 8) { SetLastError(1004); return 0; }
    u32 saved = GetLastError(), n = 0;
    uintptr_t packed = 0;
    while (names && *names && n < 5) {
        u32 index = mui_index(flags == 4 ? mui_hex(names) : LocaleNameToLCID(names, 0));
        if (index) {
            unsigned i = 0;
            while (i < n && ((packed >> (MUI_BITS * i)) & MUI_MASK) != index) ++i;
            if (i == n) packed |= (uintptr_t)index << (MUI_BITS * n++);
        }
        while (*names++) {}
    }
    if (!mui_prefer(packed)) return 0;
    if (count) *count = n;
    SetLastError(saved);
    return 1;
}

int WIN(GetThreadPreferredUILanguages, 16)
GetThreadPreferredUILanguages(u32 flags, u32 *count, u16 *out, u32 *size) {
    if (!count || !size || (!out && *size)) { SetLastError(87); return 0; }
    u32 filter = flags & ~12u;
    if ((flags & 12) == 12 || (filter && filter != 0x20 && filter != 0x30 && filter != 0x40)) {
        SetLastError(1004);
        return 0;
    }
    uintptr_t packed = mui_preferences();
    u32 indices[7], n = 0;
    for (; packed && n < 5; packed >>= MUI_BITS) {
        u32 index = packed & MUI_MASK;
        if (index && index < sizeof locales / sizeof locales[0]) indices[n++] = index;
    }
    if (filter != 0x40) {
        u32 fallback[] = {mui_index(user_language(1)), mui_index(0x409)};
        for (unsigned j = 0; j < 2; ++j) {
            u32 i = 0;
            while (i < n && indices[i] != fallback[j]) ++i;
            if (i == n && fallback[j]) indices[n++] = fallback[j];
        }
    }
    // MUI_UI_FALLBACK merges both fallback lists and adds each locale's
    // neutral parent once. A list can hold five thread preferences plus
    // the user and system defaults, each followed by one parent.
    u16 ids[14];
    u32 total = 0, need = n ? 1 : 2;
    for (u32 i = 0; i < n; ++i) {
        u16 id = locales[indices[i]].id;
        ids[total++] = id;
        need += flags & 4 ? 5 : 6;
        if (filter == 0x30) {
            u16 parent = id & 0x3ff;
            u32 j = 0;
            while (j < total && ids[j] != parent) ++j;
            if (j == total) {
                ids[total++] = parent;
                need += flags & 4 ? 5 : 3;
            }
        }
    }
    u32 capacity = *size;
    *count = total;
    *size = need;
    if (!out) return 1;
    if (capacity < need) { SetLastError(122); return 0; }
    out[0] = 0;
    for (u32 i = 0; i < total; ++i) {
        if (flags & 4) {
            u32 copied, length = 6;
            if (!preferred(ids[i], 4, &copied, out, &length)) return 0;
            out += 5;
        } else {
            int length = LCIDToLocaleName(ids[i], out, ids[i] < 0x400 ? 3 : 6, 0x08000000);
            if (!length) return 0;
            out += length;
        }
    }
    out[total ? 0 : 1] = 0;
    return 1;
}

int WIN(GetSystemPreferredUILanguages, 16)
    GetSystemPreferredUILanguages(u32 flags, u32 *count, u16 *out, u32 *size) {
    return preferred(0x409, flags, count, out, size);
}
int WIN(GetUserPreferredUILanguages, 16)
    GetUserPreferredUILanguages(u32 flags, u32 *count, u16 *out, u32 *size) {
    return preferred(user_language(1), flags, count, out, size);
}

int WIN(IsValidLocaleName, 4) IsValidLocaleName(const u16 *name) { return LocaleNameToLCID(name, 0) != 0; }

int WIN(GetUserGeoID, 4) GetUserGeoID(u32 kind) {
    // Language, keyboard and geographic preference are independent. In
    // particular, en-US as the UI default says nothing about the user.
    if (kind != 16 && kind != 14) {
        SetLastError(87);
        return -1;
    }
    u16 text[12] = {0};
    u32 bytes = sizeof text;
    if (RegGetValueW(0x80000001u, L"Control Panel\\International\\Geo",
                     kind == 16 ? L"Nation" : L"Region", 2, NULL, text, &bytes))
        return -1;
    u32 id = 0;
    for (unsigned i = 0; i < sizeof text / sizeof *text; i++) {
        if (!text[i])
            return id ? (int)id : -1;
        if (text[i] < '0' || text[i] > '9' || id > (INT32_MAX - (u32)(text[i] - '0')) / 10)
            return -1;
        id = id * 10 + text[i] - '0';
    }
    return -1;
}

#ifndef _M_IX86
// GEOIDs of the countries with known names
static const struct { u16 id; u16 iso2[3], iso3[4]; const u16 *name; } places[] = {
    {12, L"AU", L"AUS", L"Australia"}, {14, L"AT", L"AUT", L"Austria"}, {21, L"BE", L"BEL", L"Belgium"},
    {32, L"BR", L"BRA", L"Brazil"}, {39, L"CA", L"CAN", L"Canada"}, {45, L"CN", L"CHN", L"China"},
    {61, L"DK", L"DNK", L"Denmark"}, {68, L"IE", L"IRL", L"Ireland"}, {75, L"CZ", L"CZE", L"Czechia"},
    {77, L"FI", L"FIN", L"Finland"}, {84, L"FR", L"FRA", L"France"}, {94, L"DE", L"DEU", L"Germany"},
    {113, L"IN", L"IND", L"India"}, {118, L"IT", L"ITA", L"Italy"}, {122, L"JP", L"JPN", L"Japan"},
    {145, L"LI", L"LIE", L"Liechtenstein"}, {147, L"LU", L"LUX", L"Luxembourg"},
    {176, L"NL", L"NLD", L"Netherlands"}, {177, L"NO", L"NOR", L"Norway"}, {191, L"PL", L"POL", L"Poland"},
    {193, L"PT", L"PRT", L"Portugal"}, {217, L"ES", L"ESP", L"Spain"}, {221, L"SE", L"SWE", L"Sweden"},
    {223, L"CH", L"CHE", L"Switzerland"}, {235, L"TR", L"TUR", L"Turkey"},
    {242, L"GB", L"GBR", L"United Kingdom"}, {244, L"US", L"USA", L"United States"},
};
int WIN(GetGeoInfoW, 20) GetGeoInfoW(int id, u32 kind, u16 *out, int cap, u16 language) {
    enum { ISO2 = 4, ISO3 = 5, FRIENDLY = 8 };
    (void)language;
    const u16 *text = NULL;
    for (u32 i = 0; i < sizeof places / sizeof *places; ++i)
        if (places[i].id == id) text = kind == ISO2 ? places[i].iso2 : kind == ISO3 ? places[i].iso3 :
                                       kind == FRIENDLY ? places[i].name : NULL;
    if (!text || cap < 0) {
        SetLastError(kind != ISO2 && kind != ISO3 && kind != FRIENDLY ? 1004 : 87);
        return 0;
    }
    int n = 0;
    while (text[n++]) {}
    if (!cap) return n;
    if (cap < n || !out) {
        SetLastError(122);
        return 0;
    }
    for (int i = 0; i < n; ++i) out[i] = text[i];
    return n;
}
#endif

int WIN(IsValidLocale, 8) IsValidLocale(u32 id, u32 flags) {
    if ((flags != 1 && flags != 2) || id <= 0x400 || id == 0x800)
        return 0;
    return LCIDToLocaleName(id, NULL, 0, 0) != 0;
}
int WIN(ResolveLocaleName, 12) ResolveLocaleName(const u16 *name, u16 *out, int cap) {
    u32 id = LocaleNameToLCID(name, 0);
    return id ? LCIDToLocaleName(id, out, cap, 0) : 0;
}

typedef int(__stdcall *LocaleCallback)(u16 *);
typedef int(__stdcall *LocaleCallbackEx)(u16 *, u32, intptr_t);
static int enumerate_locales(LocaleCallback callback, u32 flags, int ansi) {
    if (!callback || (flags & ~7u) || (flags & 3) == 3) {
        SetLastError(callback ? 1004 : 87);
        return 0;
    }
    if (flags == 4)
        return 1; // No alternate sorts.
    for (unsigned i = 1; i < sizeof locales / sizeof locales[0]; i++) {
        u16 text[9] = {0};
        for (unsigned j = 0; j < 8; j++)
            text[7 - j] = "0123456789abcdef"[(locales[i].id >> (4 * j)) & 15];
        if (ansi) {
            char *const narrow = (char *)text; // hexadecimal digits only
            for (unsigned j = 0; j < 9; j++) narrow[j] = (char)text[j];
        }
        if (!callback(text))
            break;
    }
    return 1;
}
int WIN(EnumSystemLocalesW, 8) EnumSystemLocalesW(LocaleCallback callback, u32 flags) { return enumerate_locales(callback, flags, 0); }
#ifndef _M_IX86 // see legacy_kernel.c
int WIN(EnumSystemLocalesA, 8) EnumSystemLocalesA(LocaleCallback callback, u32 flags) { return enumerate_locales(callback, flags, 1); }
#endif
int WIN(EnumSystemLocalesEx, 16)
    EnumSystemLocalesEx(LocaleCallbackEx callback, u32 flags, intptr_t param, void *reserved) {
    if (!callback || reserved || (flags & ~63u)) {
        SetLastError(flags & ~63u ? 1004 : 87);
        return 0;
    }
    if ((flags & 15) && !(flags & 1))
        return 1; // The locale table has only standard Windows locales.
    for (unsigned i = 1; i < sizeof locales / sizeof locales[0]; i++) {
        u16 name[6];
        if (!(flags & 48) || (flags & 16)) {
            unsigned j = 1;
            while (j < i && (locales[j].id & 0x3ff) != (locales[i].id & 0x3ff))
                j++;
            if (j == i && (locales[i].id & 0x3ff) != 4) {
                locale_copy(locales[i].name, 2, name, 6);
                if (!callback(name, 1 | 16, param))
                    return 1;
            }
        }
        if (!(flags & 48) || (flags & 32)) {
            locale_copy(locales[i].name, 5, name, 6);
            if (!callback(name, 1 | 32, param))
                return 1;
        }
    }
    for (unsigned i = 0; i < SCRIPTS && (!(flags & 48) || (flags & 16)); i++) {
        u16 name[9];
        locale_copy(scripts[i].name, i ? 7 : 2, name, 9);
        if (!callback(name, 1 | 16, param))
            return 1;
    }
    return 1;
}

// A locale name is independent of the keyboard layout and the process ACP.
// Only advertise regional formatting data for profiles we actually supply.
#include "calendar.h"

// Locale names and calendar names share their text but use different
// field numbers. Both index weekdays from Monday and months from January.
static u32 locale_calendar_field(u32 field) {
    if (field >= 0x2a && field <= 0x37) return 7 + field - 0x2a;
    if (field >= 0x38 && field <= 0x43) return 0x15 + field - 0x38;
    if (field >= 0x44 && field <= 0x4f) return 0x22 + field - 0x44;
    if (field >= 0x60 && field <= 0x66) return 0x31 + field - 0x60;
    switch (field) {
    case 0x1f: return 5;       // short date
    case 0x20: return 6;       // long date
    case 0x1006: return 0x2f;  // year and month
    case 0x78: return 0x38;    // month and day
    case 0x100e: return 0x21;  // month 13
    case 0x100f: return 0x2e;  // abbreviated month 13
    default: return 0;
    }
}

#include "locale_regions.h"

static int locale_info(u32 id, u32 type, u16 *out, int cap) {
    u16 name[9], number[12];
    if (cap < 0 || (cap && !out)) {
        SetLastError(87);
        return 0;
    }
    const u32 field = type & 0xffff;
    const int numeric = !!(type & 0x20000000);
    if (type & 0x1fff0000)
        goto invalid;
    if (id == 0 || id == 0x400 || id == 0x800)
        id = id == 0x800 ? 0x409 : user_language(0);
    int n = LCIDToLocaleName(id, name, 9, 0x08000000);
    if (!n)
        return 0;
    const u16 *parent = NULL;
    for (unsigned i = 0; i < SCRIPTS; i++) {
        if (id == scripts[i].id) {
            if (field == 0x6d) return locale_copy(scripts[i].parent, i ? 2 : 0, out, cap);
            if (field == 0x71 && !numeric) return locale_copy(L"1", 1, out, cap);
            if (field == 0x5a) return locale_copy(L"", 0, out, cap);
            if (field == 0x71) n = 3; // neutral
        } else if (i && (id == 0x804 ? i == 1 : (id == 0x404 && i == 2))) {
            parent = scripts[i].name;
        }
    }
    if (parent && field == 0x6d) return locale_copy(parent, 7, out, cap);
    u32 calendar = locale_calendar_field(field);
    if (calendar) {
        const u16 *pattern = calendar_text(id, calendar);
        if (!pattern || numeric) goto invalid;
        int len = 0;
        while (pattern[len]) ++len;
        return locale_copy(pattern, len, out, cap);
    }
    const u16 *text = NULL;
    int value = -1;
    switch (field) {
    case 0x79:   // LOCALE_SSHORTTIME
    case 0x1003: // LOCALE_STIMEFORMAT
        if (id == 0x409 || id == 9)
            text = field == 0x79 ? L"h:mm tt" : L"h:mm:ss tt";
        else if (id == 0x809 || id == 0x407 || id == 7 || id == 0x7f)
            text = field == 0x79 ? L"HH:mm" : L"HH:mm:ss";
        else
            goto invalid;
        break;
    case 1:
    case 9:
        value = id;
        break;
    case 0x5c:
        text = name;
        break;
    case 0x59:
    case 0x6d:
        if (n == 1)
            text = field == 0x59 ? L"iv" : L"";
        else {
            name[field == 0x6d && n == 3 ? 0 : 2] = 0;
            text = name;
        }
        break;
    case 0x5a:
        text = n == 1 ? L"IV" : n == 3 ? L"" : name + 3;
        break;
    case 0x70: { // LOCALE_IREADINGLAYOUT
        // Chinese, Japanese and Korean also support vertical lines in
        // right-to-left columns. Other locales in the table read LTR.
        unsigned language = id & 0x3ff;
        value = language == 4 || language == 0x11 || language == 0x12 ? 2 : 0;
        break;
    }
    case 0x71:
        value = n == 3;
        break;
    case 0x22:   // LOCALE_ILDATE
    case 0x25:   // LOCALE_ITLZERO
    case 0x1005: // LOCALE_ITIMEMARKPOSN
    case 0x1009: // LOCALE_ICALENDARTYPE
    case 0x100a: // LOCALE_IPAPERSIZE
    case 0x1014: { // LOCALE_IDIGITSUBSTITUTION
        // Keep these queries consistent with the Gregorian calendar and
        // the h:mm:ss tt (US) / HH:mm:ss (GB and Germany) time patterns.
        int us = id == 0x409 || id == 9;
        if (!us && id != 0x809 && id != 0x407 && id != 7)
            goto invalid;
        if (field == 0x22 || field == 0x25)
            value = !us;
        else if (field == 0x1005)
            value = 0; // suffix
        else if (field == 0x100a)
            value = us ? 1 : 9; // Letter or A4
        else
            value = 1; // Gregorian calendar, no digit substitution
        break;
    }
    default:
        if ((text = region_text(id, field))) {
            if (!numeric) break;
            if (*text < '0' || *text > '9') goto invalid;
            for (value = 0; *text >= '0' && *text <= '9'; ++text) value = value * 10 + *text - '0';
            if (*text) goto invalid;
            break;
        }
        if (id != 0x409 && id != 9 && id != 0x7f)
            goto invalid;
        switch (field) {
        case 0xb:
            value = 437;
            break;
        case 0x1004:
            value = 1252;
            break;
        case 0x1011:
            value = 10000;
            break;
        case 0xc:
        case 0xf:
        case 0x17:
            text = L",";
            break;
        case 0xe:
        case 0x16:
            text = L".";
            break;
        case 0x10:
        case 0x18:
            text = L"3;0";
            break;
        case 0x11:
        case 0x19:
        case 0x1a:
            value = 2;
            break;
        case 0x12:
        case 0x1010:
            value = 1;
            break;
        case 0x13:
            text = L"0123456789";
            break;
        case 0x1d:
            text = L"/";
            break;
        case 0x1e:
            text = L":";
            break;
        case 0x28:
            text = L"AM";
            break;
        case 0x29:
            text = L"PM";
            break;
        case 0x50:
            text = L"";
            break;
        case 0x51:
            text = L"-";
            break;
        default:
            if (id == 0x7f)
                goto invalid;
            switch (field) {
            case 2:
            case 0x72:
            case 0x73:
                text = n == 3 ? L"English" : L"English (United States)";
                break;
            case 3:
                text = L"ENU";
                break;
            case 4:
            case 0x6f:
            case 0x1001:
                text = L"English";
                break;
            case 5:
            case 10:
            case 13:
            case 0x1c:
            case 0x54:
            case 0x56:
                value = 1;
                break;
            case 6:
            case 8:
            case 0x1002:
                text = L"United States";
                break;
            case 7:
            case 0x68:
                text = L"USA";
                break;
            case 0x67:
                text = L"eng";
                break;
            case 0x14:
                text = L"$";
                break;
            case 0x15:
                text = L"USD";
                break;
            case 0x1007:
            case 0x1008:
                text = L"US Dollar";
                break;
            case 0x24:
                value = 1;
                break;
            case 0x26:
            case 0x27:
            case 0x1b:
            case 0x21:
            case 0x23:
            case 0x55:
            case 0x57:
            case 0x100d:
                value = 0;
                break;
            case 0x100c:
                value = 6;
                break;
            default:
                goto invalid;
            }
        }
    }
    if (numeric) {
        if (value < 0)
            goto invalid;
        if (!cap)
            return 2;
        if (cap < 2) {
            SetLastError(122);
            return 0;
        }
        out[0] = value;
        out[1] = (u32)value >> 16;
        return 2;
    }
    if (value >= 0) {
        u16 *p = number + 11;
        *p = 0;
        int base = (field == 1 || field == 9) ? 16 : 10;
        do {
            *--p = L"0123456789abcdef"[value % base];
            value /= base;
        } while (value || (base == 16 && p > number + 7));
        text = p;
    }
    int len = 0;
    while (text[len])
        len++;
    return locale_copy(text, len, out, cap);
invalid:
    SetLastError(1004);
    return 0;
}
int WIN(GetLocaleInfoEx, 16) GetLocaleInfoEx(const u16 *name, u32 type, u16 *out, int cap) {
    u32 id = LocaleNameToLCID(name, 0x08000000);
    return id ? locale_info(id, type, out, cap) : 0;
}
int WIN(GetLocaleInfoW, 16) GetLocaleInfoW(u32 id, u32 type, u16 *out, int cap) {
    return locale_info(id, type, out, cap);
}
u32 WIN(VerLanguageNameW, 12) VerLanguageNameW(u32 language, u16 *out, u32 room) {
    u16 text[80] = L"Language Neutral";
    language &= 0xffff;
    if (language && language != 0x7f && !GetLocaleInfoW(language, 0x72, text, 80)) { // LOCALE_SENGLISHDISPLAYNAME
        static const u16 unknown[] = L"Unknown language (0x";
        u32 n = 0;
        for (; unknown[n]; ++n) text[n] = unknown[n];
        for (int shift = 12; shift >= 0; shift -= 4) text[n++] = (u16) "0123456789abcdef"[language >> shift & 15];
        text[n++] = ')';
        text[n] = 0;
    }
    u32 n = 0;
    while (text[n]) ++n;
    if (!out || !room) return n + 1;
    u32 i = 0;
    for (; i < n && i + 1 < room; ++i) out[i] = text[i];
    out[i] = 0;
    return n < room ? n : n + 1;
}
#include "number_format.h"
#include "currency_format.h"
#ifdef _M_X64
#include "date_text.h"
#endif

typedef struct {
    u16 first, flags, lower, upper;
} Properties;
static const Properties ranges[] = {
#include "nls.inc"
};
static const Properties *properties(u16 code) {
    unsigned lo = 0, hi = sizeof ranges / sizeof ranges[0];
    while (lo + 1 < hi) {
        unsigned mid = lo + (hi - lo) / 2;
        if (ranges[mid].first <= code)
            lo = mid;
        else
            hi = mid;
    }
    return ranges + lo;
}

// USER32 character traversal never advances past a terminating NUL. Keep
// combining marks with their base and avoid splitting surrogate pairs.
static int mark(u16 c) { return (properties(c)->flags & 0x400) != 0; }
static int pair(u16 first, u16 last) {
    return first >= 0xd800 && first <= 0xdbff && last >= 0xdc00 && last <= 0xdfff;
}
WIN(CharNextW, 4) const u16 *CharNextW(const u16 *p) {
    if (!p || !*p)
        return p;
    p += pair(p[0], p[1]) ? 2 : 1;
    while (*p && mark(*p))
        ++p;
    return p;
}
WIN(CharPrevW, 8) const u16 *CharPrevW(const u16 *first, const u16 *p) {
    if (!first || !p || p <= first)
        return first;
    --p;
    while (p > first && mark(*p))
        --p;
    if (p > first && pair(p[-1], *p))
        --p;
    return p;
}

#ifdef _M_IX86
u32 __stdcall GetACP(void);
#endif
static int utf8_page(u16 cp) {
#ifdef _M_IX86
    if (cp == 0 || cp == 1 || cp == 3)
        return GetACP() == 65001;
#else
    cp = code_page(cp);
#endif
    return cp == 65001;
}
// Invalid or truncated UTF-8 bytes advance by one, so even malformed input
// can be traversed without skipping the terminator or looping forever.
static unsigned bounded_char_bytes(const u8 *p, unsigned remaining) {
    unsigned c = *p;
    if (c < 0xc2 || c > 0xf4)
        return 1;
    unsigned n = c < 0xe0 ? 2 : c < 0xf0 ? 3 : 4;
    if (n > remaining) return 1;
    for (unsigned i = 1; i < n; ++i)
        if ((p[i] & 0xc0) != 0x80)
            return 1;
    if ((c == 0xe0 && p[1] < 0xa0) || (c == 0xed && p[1] >= 0xa0) ||
        (c == 0xf0 && p[1] < 0x90) || (c == 0xf4 && p[1] >= 0x90))
        return 1;
    return n;
}
static unsigned char_bytes(const u8 *p) { return bounded_char_bytes(p, 4); }
WIN(CharNextExA, 12) const u8 *CharNextExA(u16 cp, const u8 *p, u32 flags) {
    (void)flags;
    if (!p || !*p)
        return p;
    return p + (utf8_page(cp) ? char_bytes(p) : 1);
}
WIN(CharPrevExA, 16) const u8 *CharPrevExA(u16 cp, const u8 *first, const u8 *p, u32 flags) {
    (void)flags;
    if (!first || !p || p <= first)
        return first;
    const u8 *q = p - 1;
    if (utf8_page(cp) && (*q & 0xc0) == 0x80) {
        while (q > first && p - q < 4 && (*q & 0xc0) == 0x80)
            --q;
        if (q + char_bytes(q) == p)
            return q;
    }
    return p - 1;
}
WIN(CharNextA, 4) const u8 *CharNextA(const u8 *p) { return CharNextExA(0, p, 0); }
WIN(CharPrevA, 8) const u8 *CharPrevA(const u8 *first, const u8 *p) {
    return CharPrevExA(0, first, p, 0);
}

// USER32 encodes a single UTF-16 unit directly in the low word. Otherwise
// the argument is a mutable string and the original address is returned.
static u16 map_unit(u16 c, int upper) {
    const Properties *p = properties(c);
    return c + (upper ? p->upper : p->lower);
}
static u16 *map_user_string(u16 *s, int upper) {
    if ((uintptr_t)s <= UINT16_MAX)
        return (u16 *)(uintptr_t)map_unit((u16)(uintptr_t)s, upper);
    for (u16 *p = s; *p; ++p)
        *p = map_unit(*p, upper);
    return s;
}
WIN(CharUpperW, 4) u16 *CharUpperW(u16 *s) { return map_user_string(s, 1); }
WIN(CharLowerW, 4) u16 *CharLowerW(u16 *s) { return map_user_string(s, 0); }

#ifdef _M_IX86
u32 WIN(CharUpperBuffW, 8) CharUpperBuffW(u16 *text, u32 count) {
    for (u32 i = 0; text && i < count; ++i) text[i] = map_unit(text[i], 1);
    return text ? count : 0;
}
u32 WIN(CharLowerBuffW, 8) CharLowerBuffW(u16 *text, u32 count) {
    if (!text) return 0;
    for (u32 i = 0; i < count; ++i) text[i] = map_unit(text[i], 0);
    return count;
}
#endif

CRT int ___lc_collate_cp_func(void) { return 0; } // MSVCRT C locale
int WIN(AreFileApisANSI, 0) AreFileApisANSI(void) { return 1; }

static int length(const u16 *s, int n) {
    if (!s || !n || n < -1)
        return 0;
    if (n >= 0)
        return n;
    n = 0;
    while (s[n])
        n++;
    return n + 1;
}

int WIN(GetStringTypeW, 16) GetStringTypeW(u32 type, const u16 *s, int n, u16 *out) {
    if (type != 1) {
        SetLastError(1004);
        return 0;
    }
    n = length(s, n);
    if (!n || !out || out == s) {
        SetLastError(87);
        return 0;
    }
    for (int i = 0; i < n; i++)
        out[i] = properties(s[i])->flags & 0x3ff;
    return 1;
}
int WIN(GetStringTypeExW, 20) GetStringTypeExW(u32 locale, u32 type, const u16 *s, int n, u16 *out) {
    (void)locale; // Unicode character categories are not locale-dependent.
    return GetStringTypeW(type, s, n, out);
}
#ifndef _M_IX86
__declspec(dllimport)
#endif
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
#include "ansi_queries.h"

// An ANSI call uses the process code page, including WXE's UTF-8 PE32
// default. Neither entry point receives a capacity, so preserve malformed
// bytes and characters whose mapping would expand the in-place buffer.
static unsigned map_ansi_char(u8 *out, const u8 *src, unsigned n, int utf8, int upper) {
    if (*src < 128) {
        *out = (u8)map_unit(*src, upper);
        return 1;
    }
    if (n != 4 && (!utf8 || n > 1)) {
        u16 c;
        u32 page = utf8 ? 65001 : 1252;
        if (MultiByteToWideChar(page, 0, (const char *)src, n, &c, 1) == 1) {
            u16 mapped = map_unit(c, upper);
            char bytes[4];
            int len = WideCharToMultiByte(page, 0, &mapped, 1, bytes, 4, NULL, NULL);
            if (len > 0 && (unsigned)len <= n && bytes[0] != '?') {
                for (int i = 0; i < len; ++i) out[i] = (u8)bytes[i];
                return (unsigned)len;
            }
        }
    }
    for (unsigned i = 0; i < n; ++i) out[i] = src[i];
    return n;
}

static char *map_user_ansi(char *s, int upper) {
    int utf8 = utf8_page(0);
    if ((uintptr_t)s <= UINT16_MAX) {
        u8 src[3] = {(u8)(uintptr_t)s, (u8)((uintptr_t)s >> 8), 0};
        u8 out[2] = {0, 0};
        map_ansi_char(out, src, utf8 ? char_bytes(src) : 1, utf8, upper);
        return (char *)(uintptr_t)(out[0] | (out[1] << 8));
    }
    u8 *out = (u8 *)s;
    for (const u8 *p = out; *p;) {
        unsigned n = utf8 ? char_bytes(p) : 1;
        out += map_ansi_char(out, p, n, utf8, upper);
        p += n;
    }
    *out = 0;
    return s;
}
WIN(CharUpperA, 4) char *CharUpperA(char *s) { return map_user_ansi(s, 1); }
WIN(CharLowerA, 4) char *CharLowerA(char *s) { return map_user_ansi(s, 0); }

#ifdef _M_IX86
// Unlike CharLowerA, every byte in the caller's span participates,
// including embedded NULs. Never append a terminator or complete a split
// UTF-8 sequence from bytes outside the buffer.
static u32 map_buffer_ansi(char *text, u32 count, int upper) {
    if (!text || !count) return 0;
    int utf8 = utf8_page(0);
    u8 *bytes = (u8 *)text;
    u32 written = 0;
    for (u32 i = 0; i < count;) {
        unsigned n = utf8 ? bounded_char_bytes(bytes + i, count - i) : 1;
        written += map_ansi_char(bytes + written, bytes + i, n, utf8, upper);
        i += n;
    }
    return written;
}
u32 WIN(CharLowerBuffA, 8) CharLowerBuffA(char *text, u32 count) { return map_buffer_ansi(text, count, 0); }
u32 WIN(CharUpperBuffA, 8) CharUpperBuffA(char *text, u32 count) { return map_buffer_ansi(text, count, 1); }
#endif

// Both ANSI entry points take an LCID. Use the locale's ANSI page even on
// PE32, whose process default is UTF-8. Only Western locales in the table
// have a legacy page implemented by WXE (1252).
int WIN(GetStringTypeA, 20) GetStringTypeA(u32 locale, u32 type, const char *s, int n, u16 *out) {
    if (type != 1) {
        SetLastError(1004);
        return 0;
    }
    if (!s || !out || (const void *)s == (void *)out || !n || n < -1) {
        SetLastError(87);
        return 0;
    }
    if (locale == 0 || locale == 0x400 || locale == 0x800)
        locale = locale == 0x800 ? 0x409 : user_language(0);
    if (!LCIDToLocaleName(locale, NULL, 0, 0))
        return 0;
    switch (locale & 0x3ff) {
    case 0x04: case 0x11: case 0x12: case 0x15: case 0x19: case 0x1f:
        SetLastError(87);
        return 0;
    }
    if (n == -1) {
        n = lstrlenA(s);
        if (n == INT32_MAX) {
            SetLastError(87);
            return 0;
        }
        ++n;
    }
    // CP1252 maps each byte to one UTF-16 unit. Classify the converted
    // units in place without a second caller-sized allocation.
    if (!MultiByteToWideChar(1252, 0, s, n, out, n))
        return 0;
    for (int i = 0; i < n; ++i)
        out[i] = properties(out[i])->flags & 0x3ff;
    return 1;
}
int WIN(GetStringTypeExA, 20) GetStringTypeExA(u32 locale, u32 type, const char *s, int n, u16 *out) {
    return GetStringTypeA(locale, type, s, n, out);
}
// Sort keys and hashes follow CompareStringEx in strings.c: upper case letters
// decide first, then the first difference in case, where capitals come last.
u16 wxe_uppercase(u16);
static u32 key_unit(u8 *out, u32 at, u32 cap, u32 value) {
    // Three bytes above the separators 0 and 1
    const u8 bytes[3] = {(u8)((value >> 14) + 2), (u8)((value >> 7 & 127) + 2), (u8)((value & 127) + 2)};
    for (u32 i = 0; i < 3; i++, at++)
        if (at < cap) out[at] = bytes[i];
    return at;
}
static int sort_key(u32 flags, const u16 *src, int n, u8 *out, int cap) {
    enum { HASH = 0x40000, IGNORE = 1 | 0x10 };
    int fold = flags & IGNORE;
    if (flags & HASH) {
        u32 hash = 2166136261u;
        for (int i = 0; i < n; i++) hash = (hash ^ (fold ? wxe_uppercase(src[i]) : src[i])) * 16777619u;
        if (cap && cap < 4) {
            SetLastError(122);
            return 0;
        }
        for (u32 i = 0; cap && i < 4; i++) out[i] = (u8)(hash >> 8 * i);
        return 4;
    }
    if (n > (INT32_MAX - 3) / 6) {
        SetLastError(87);
        return 0;
    }
    u32 at = 0;
    for (int i = 0; i < n; i++) at = key_unit(out, at, cap, wxe_uppercase(src[i]));
    if (at < (u32)cap) out[at] = 1;
    at++;
    for (int i = 0; i < n && !fold; i++)
        at = key_unit(out, at, cap, src[i] == wxe_uppercase(src[i]) ? 0x10000 : src[i]);
    if (at < (u32)cap) out[at] = 1;
    at++;
    if (at < (u32)cap) out[at] = 0;
    at++;
    if (cap && at > (u32)cap) {
        SetLastError(122);
        return 0;
    }
    return at;
}

int WIN(LCMapStringEx, 36) LCMapStringEx(const u16 *locale, u32 flags, const u16 *src, int n, u16 *out,
                                         int cap, const void *version, void *reserved, intptr_t sort) {
    int terminated = n < 0;
    n = length(src, n);
    if (!n || cap < 0 || (cap && !out) || version || reserved || sort) {
        SetLastError(87);
        return 0;
    }
    u32 id = LocaleNameToLCID(locale, 0);
    if (!id)
        return 0;
    // LCMAP_SORTKEY or LCMAP_HASH with the comparison flags known there
    if ((flags & ~0x08001011u) == 0x400 || (flags & ~0x08001011u) == 0x40000)
        return sort_key(flags, src, n - terminated, (u8 *)out, cap);
    u32 mode = flags & ~0x01000000u;
    if (mode != 0x100 && mode != 0x200) {
        SetLastError(1004);
        return 0;
    }
    if (!cap)
        return n;
    if (cap < n) {
        SetLastError(122);
        return 0;
    }
    for (int i = 0; i < n; i++) {
        u16 c = src[i];
        const Properties *p = properties(c);
        u16 mapped = c + (mode == 0x100 ? p->lower : p->upper);
        if ((flags & 0x01000000) && id == 0x41f) {
            if (mode == 0x200 && c == 'i')
                mapped = 0x130;
            if (mode == 0x100 && c == 'I')
                mapped = 0x131;
        }
        out[i] = mapped;
    }
    return n;
}
int WIN(LCMapStringW, 24) LCMapStringW(u32 locale, u32 flags, const u16 *src, int n, u16 *out, int cap) {
    u16 name[6];
    if (!LCIDToLocaleName(locale, name, 6, 0))
        return 0;
    return LCMapStringEx(name, flags, src, n, out, cap, NULL, NULL, 0);
}

// RFC 3492 Bootstring for DNS labels. This subset accepts ASCII and
// precomposed BMP letters and digits. Combining sequences and scripts
// requiring context or bidi validation need a full IDNA provider.
static u32 adapt(u32 delta, u32 count, int first) {
    delta /= first ? 700 : 2;
    delta += delta / count;
    u32 k = 0;
    while (delta > 455) {
        delta /= 35;
        k += 36;
    }
    return k + 36 * delta / (delta + 38);
}
static unsigned threshold(unsigned k, unsigned bias) {
    if (k <= bias)
        return 1;
    return k - bias > 26 ? 26 : k - bias;
}
static u16 digit(u32 v) { return v < 26 ? 'a' + v : '0' + v - 26; }
static int valid_char(u16 c, u32 flags) {
    if (c < 128)
        return c > 32 && c < 127 && (!(flags & 2) || c == '-' || (properties(c)->flags & 0x104));
    if ((c >= 0x590 && c < 0x900) || (c >= 0xfb1d && c <= 0xfdff) || c >= 0xfe00)
        return 0;
    return !!(properties(c)->flags & 0x104);
}
static int prefix(const u16 *s, u32 len) {
    return len >= 4 && (s[0] | 32) == 'x' && (s[1] | 32) == 'n' && s[2] == '-' && s[3] == '-';
}
static u32 encode_label(const u16 *s, u32 len, u16 *out) {
    u32 basic = 0, used = 4;
    for (u32 j = 0; j < len; j++)
        if (s[j] < 128)
            basic++;
    if (basic == len) {
        for (u32 j = 0; j < len; j++)
            out[j] = s[j];
        return len;
    }
    if (prefix(s, len))
        return 0;
    out[0] = 'x';
    out[1] = 'n';
    out[2] = out[3] = '-';
    for (u32 j = 0; j < len; j++)
        if (s[j] < 128) {
            if (used == 63)
                return 0;
            out[used++] = s[j];
        }
    if (basic) {
        if (used == 63)
            return 0;
        out[used++] = '-';
    }
    u32 n = 128, delta = 0, bias = 72, done = basic;
    while (done < len) {
        u32 m = 65536;
        for (u32 j = 0; j < len; j++)
            if (s[j] >= n && s[j] < m)
                m = s[j];
        delta += (m - n) * (done + 1);
        n = m;
        for (u32 j = 0; j < len; j++) {
            if (s[j] < n)
                delta++;
            if (s[j] != n)
                continue;
            u32 q = delta;
            for (u32 k = 36;; k += 36) {
                u32 t = threshold(k, bias);
                if (q < t)
                    break;
                if (used == 63)
                    return 0;
                out[used++] = digit(t + (q - t) % (36 - t));
                q = (q - t) / (36 - t);
            }
            if (used == 63)
                return 0;
            out[used++] = digit(q);
            bias = adapt(delta, done + 1, done == basic);
            delta = 0;
            done++;
        }
        n++;
        delta++;
    }
    return used;
}
static u32 decode_label(const u16 *s, u32 len, u16 *out, u32 flags) {
    if (!prefix(s, len)) {
        for (u32 j = 0; j < len; j++)
            out[j] = s[j];
        return len;
    }
    u32 pos = 4, count = 0, n = 128, bias = 72, i = 0;
    for (u32 j = 4; j < len; j++)
        if (s[j] == '-')
            pos = j + 1;
    if (pos == len || pos == 5)
        return 0;
    for (u32 j = 4; j + 1 < pos; j++)
        out[count++] = s[j];
    while (pos < len) {
        u32 previous = i, w = 1;
        for (u32 k = 36;; k += 36) {
            if (pos >= len)
                return 0;
            u32 c = s[pos++], v;
            if ((c | 32) - 'a' < 26)
                v = (c | 32) - 'a';
            else if (c - '0' < 10)
                v = c - '0' + 26;
            else
                return 0;
            if (v > (UINT32_MAX - i) / w)
                return 0;
            i += v * w;
            u32 t = threshold(k, bias);
            if (v < t)
                break;
            if (w > UINT32_MAX / (36 - t))
                return 0;
            w *= 36 - t;
        }
        if (i / (count + 1) > 65535 - n)
            return 0;
        bias = adapt(i - previous, count + 1, !previous);
        n += i / (count + 1);
        i %= count + 1;
        if (!valid_char(n, flags) || count == 63)
            return 0;
        for (u32 j = count; j > i; j--)
            out[j] = out[j - 1];
        out[i++] = n;
        count++;
    }
    return count;
}
static int convert_idn(u32 flags, const u16 *src, int len, u16 *out, int cap, int ascii) {
    if (!src || !len || len < -1 || cap < 0 || (cap && !out) || out == src) {
        SetLastError(87);
        return 0;
    }
    if (flags & ~3u) {
        SetLastError(1004);
        return 0;
    }
    if (len == -1) {
        len = 0;
        while (len <= 255 && src[len])
            len++;
        len++;
    }
    if (len > 256)
        goto bad;
    int nul = !src[len - 1];
    len -= nul;
    if (!len)
        goto bad;
    u16 result[256];
    u32 used = 0;
    for (int pos = 0; pos < len;) {
        u16 label[63], mapped[63];
        u32 count = 0;
        while (pos < len) {
            u16 c = src[pos];
            if (c == '.' || (ascii && (c == 0x3002 || c == 0xff0e || c == 0xff61)))
                break;
            if (count == 63 || (!ascii && c >= 128) || !valid_char(c, flags))
                goto bad;
            label[count++] = c;
            pos++;
        }
        if (!count || ((flags & 2) && (label[0] == '-' || label[count - 1] == '-')))
            goto bad;
        if (ascii) {
            int unicode = 0;
            for (u32 j = 0; j < count; j++)
                unicode |= label[j] >= 128;
            if (unicode)
                for (u32 j = 0; j < count; j++)
                    label[j] += properties(label[j])->lower;
            if (prefix(label, count) && !decode_label(label, count, mapped, flags))
                goto bad;
        }
        u32 n = ascii ? encode_label(label, count, mapped) : decode_label(label, count, mapped, flags);
        if (!n || used + n > 254)
            goto bad;
        for (u32 j = 0; j < n; j++)
            result[used++] = mapped[j];
        if (pos < len) {
            result[used++] = '.';
            pos++;
        }
    }
    if (used > 253 + (u32)(result[used - 1] == '.'))
        goto bad;
    if (nul)
        result[used++] = 0;
    if (!cap)
        return used;
    if ((u32)cap < used) {
        SetLastError(122);
        return 0;
    }
    for (u32 j = 0; j < used; j++)
        out[j] = result[j];
    return used;
bad:
    SetLastError(123);
    return 0;
}
int WIN(IdnToAscii, 20) IdnToAscii(u32 flags, const u16 *src, int len, u16 *out, int cap) {
    return convert_idn(flags, src, len, out, cap, 1);
}
int WIN(IdnToUnicode, 20) IdnToUnicode(u32 flags, const u16 *src, int len, u16 *out, int cap) {
    return convert_idn(flags, src, len, out, cap, 0);
}
