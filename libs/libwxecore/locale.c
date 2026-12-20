// Shared and per-thread UCRT locale API for WXE. Keep category selection in one
// atomic bitmask, so switching LC_ALL publishes all five changes together.
#include <stddef.h>
#include <stdint.h>

#ifdef WXE_HOST_TEST
#include <stdlib.h>
#define EXPORT
#define setlocale test_setlocale
#define localeconv test_localeconv
#else
#define EXPORT __declspec(dllexport)
__declspec(dllimport) void EnterCriticalSection(void *);
__declspec(dllimport) void LeaveCriticalSection(void *);
#endif
// Win64 RTL_CRITICAL_SECTION in its initialized, unowned state. MSVCP
// can call setlocale again while its outer lock is held by this thread.
static uint64_t locale_guard[5] = {0, UINT32_MAX};
EXPORT void _lock_locales(void) { EnterCriticalSection(locale_guard); }
EXPORT void _unlock_locales(void) { LeaveCriticalSection(locale_guard); }

typedef uint16_t Unit;
typedef struct {
    unsigned categories, multibyte;
    const Unit *names[6];
} LocaleState;
static LocaleState shared;
#ifdef WXE_HOST_TEST
static unsigned GetACP(void) { return 1252; }
static unsigned GetOEMCP(void) { return 1252; }
static _Thread_local LocaleState *local;
static LocaleState *thread_state(void) { return local; }
static int set_thread_state(LocaleState *state) { local = state; return 1; }
static void *allocate(size_t bytes) { return calloc(1, bytes); }
static void release(void *state) { free(state); }
#else
__declspec(dllimport) unsigned GetACP(void);
__declspec(dllimport) unsigned GetOEMCP(void);
__declspec(dllimport) void *GetProcessHeap(void);
__declspec(dllimport) void *HeapAlloc(void *, unsigned, size_t);
__declspec(dllimport) int HeapFree(void *, unsigned, void *);
__declspec(dllimport) unsigned FlsAlloc(void (*)(void *));
__declspec(dllimport) void *FlsGetValue(unsigned);
__declspec(dllimport) int FlsSetValue(unsigned, void *);
static void *allocate(size_t bytes) { return HeapAlloc(GetProcessHeap(), 8, bytes); }
static void release(void *state) {
    if (state) HeapFree(GetProcessHeap(), 0, state);
}
// WXE's FLS follows the owning thread and releases private state on exit.
static unsigned slot = UINT32_MAX;
static LocaleState *thread_state(void) {
    unsigned index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    return index == UINT32_MAX ? NULL : FlsGetValue(index);
}
// Called while holding locale_guard.
static int set_thread_state(LocaleState *state) {
    unsigned index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX) {
        index = FlsAlloc(release);
        if (index == UINT32_MAX) return 0;
        __atomic_store_n(&slot, index, __ATOMIC_RELEASE);
    }
    return FlsSetValue(index, state);
}
#endif
static LocaleState *active(void) {
    LocaleState *state = thread_state();
    return state ? state : &shared;
}
static void copy_settings(LocaleState *dest, LocaleState *source) {
    dest->categories = __atomic_load_n(&source->categories, __ATOMIC_ACQUIRE);
    dest->multibyte = __atomic_load_n(&source->multibyte, __ATOMIC_ACQUIRE);
}
EXPORT int _configthreadlocale(int mode) {
    if (mode < 0 || mode > 2) return -1;
    LocaleState *state = thread_state();
    int previous = state ? 1 : 2;
    if (!mode || mode == previous) return previous;
    _lock_locales();
    if (mode == 1) {
        state = allocate(sizeof *state);
        if (state) copy_settings(state, &shared);
        if (!state || !set_thread_state(state)) {
            release(state);
            previous = -1;
        }
    } else if (set_thread_state(NULL)) {
        release(state);
    } else {
        previous = -1;
    }
    _unlock_locales();
    return previous;
}
enum { COLLATE = 1, CTYPE, MONETARY, NUMERIC, TIME };
static const Unit english[] = {'e','n','-','U','S',0};
static const Unit c_name[] = {'C',0};
static const Unit utf8_name[] = {'e','n','_','U','S','.','U','T','F','-','8',0};

static int enabled(LocaleState *state, int category) {
    return (__atomic_load_n(&state->categories, __ATOMIC_ACQUIRE) & (1u << category)) != 0;
}

static int matches(const Unit *s, const char *name) {
    while (*s && *name) {
        unsigned c = *s++;
        if (c >= 'A' && c <= 'Z') c += 32;
        if (c != (unsigned char)*name++) return 0;
    }
    return !*s && !*name;
}

static const Unit *select_locale(LocaleState *state, unsigned category, const Unit *name) {
    if (category > TIME) return NULL;
    if (name) {
        unsigned mask = category ? 1u << category : 0x3e;
        if (matches(name, "c") || !*name) {
            __atomic_fetch_and(&state->categories, ~mask, __ATOMIC_ACQ_REL);
        } else if (matches(name, "en_us.utf-8") || matches(name, "en-us.utf-8") ||
                   matches(name, "en_us.utf8") || matches(name, ".utf8") ||
                   matches(name, ".utf-8") || matches(name, "c.utf-8")) {
            __atomic_fetch_or(&state->categories, mask, __ATOMIC_ACQ_REL);
        } else {
            return NULL;
        }
    }
    return enabled(state, category ? category : CTYPE) ? utf8_name : c_name;
}

EXPORT const Unit *_wsetlocale(unsigned category, const Unit *name) {
    _lock_locales();
    const Unit *result = select_locale(active(), category, name);
    _unlock_locales();
    return result;
}

static int widen_name(Unit tmp[32], const char *name) {
    if (name) {
        size_t i = 0;
        while (name[i]) {
            if (i + 1 == 32) return 0;
            tmp[i] = (unsigned char)name[i];
            i++;
        }
        tmp[i] = 0;
    }
    return 1;
}
EXPORT const char *setlocale(unsigned category, const char *name) {
    Unit tmp[32];
    if (!widen_name(tmp, name)) return NULL;
    const Unit *result = _wsetlocale(category, name ? tmp : NULL);
    return result ? (result == utf8_name ? "en_US.UTF-8" : "C") : NULL;
}

// _locale_t is an opaque snapshot. Creating a handle must not change
// the calling thread or any other thread's category selection.
EXPORT LocaleState *_wcreate_locale(unsigned category, const Unit *name) {
    if (!name || category > TIME) return NULL;
    LocaleState *state = allocate(sizeof *state);
    if (state && !select_locale(state, category, name)) {
        release(state);
        return NULL;
    }
    return state;
}
EXPORT LocaleState *_create_locale(unsigned category, const char *name) {
    Unit tmp[32];
    return name && widen_name(tmp, name) ? _wcreate_locale(category, tmp) : NULL;
}
EXPORT LocaleState *_get_current_locale(void) {
    LocaleState *state = allocate(sizeof *state);
    if (state) copy_settings(state, active());
    return state;
}
EXPORT void _free_locale(LocaleState *state) { release(state); }

EXPORT const Unit **___lc_locale_name_func(void) {
    LocaleState *state = active();
    _lock_locales();
    for (unsigned i = COLLATE; i <= TIME; ++i)
        __atomic_store_n(&state->names[i], enabled(state, i) ? english : NULL, __ATOMIC_RELEASE);
    _unlock_locales();
    return state->names;
}
EXPORT unsigned ___lc_codepage_func(void) { return enabled(active(), CTYPE) ? 65001 : 0; }
// Locale-independent MBCS routines use this separate selection. WXE
// implements only CP1252 and UTF-8. Never silently accept another page.
EXPORT int _setmbcp(int page) {
    if (page == -2) page = (int)GetOEMCP();
    else if (page == -3) page = (int)GetACP();
    else if (page == -4) page = (int)___lc_codepage_func();
    if (page != 0 && page != 1252 && page != 65001) return -1;
    __atomic_store_n(&active()->multibyte, (unsigned)page, __ATOMIC_RELEASE);
    return 0;
}
EXPORT int _getmbcp(void) {
    unsigned cp = __atomic_load_n(&active()->multibyte, __ATOMIC_ACQUIRE);
    return cp == 65001 ? 65001 : 0;
}
EXPORT unsigned ___lc_collate_cp_func(void) { return enabled(active(), COLLATE) ? 65001 : 0; }
EXPORT int ___mb_cur_max_func(void) { return enabled(active(), CTYPE) ? 4 : 1; }

// UCRT bit flags. Index -1 denotes EOF. Non-ASCII UTF-8 bytes are not
// complete characters and cannot be classified in isolation.
EXPORT const uint16_t *__pctype_func(void) {
    static uint16_t table[257];
    static unsigned ready;
    unsigned expected = 0;
    if (__atomic_compare_exchange_n(&ready, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) {
        for (unsigned c = 0; c < 128; c++) {
            unsigned flags = 0;
            if (c < 32 || c == 127) flags = 32;
            else if (c >= 'A' && c <= 'Z') flags = 0x101;
            else if (c >= 'a' && c <= 'z') flags = 0x102;
            else if (c >= '0' && c <= '9') flags = 4;
            else if (c > 32) flags = 16;
            if (c == 32 || (c >= 9 && c <= 13)) flags |= 8;
            if (c == 32) flags |= 64;
            if ((flags & 4) || (c >= 'A' && c <= 'F') || (c >= 'a' && c <= 'f')) flags |= 128;
            table[c + 1] = (uint16_t)flags;
        }
        __atomic_store_n(&ready, 2, __ATOMIC_RELEASE);
    }
    while (__atomic_load_n(&ready, __ATOMIC_ACQUIRE) != 2) {}
    return table + 1;
}

// Win64 lconv includes a second set of wide text fields.
struct conventions {
    const char *decimal, *thousands, *group, *iso, *currency, *money_decimal,
               *money_thousands, *money_group, *positive, *negative;
    unsigned char digits[8];
    const Unit *wdecimal, *wthousands, *wiso, *wcurrency, *wmoney_decimal,
               *wmoney_thousands, *wpositive, *wnegative;
};
// /J makes plain char unsigned. A missing monetary value uses CHAR_MAX,
// independent of category switches and the order of DLL initialization.
static unsigned unsigned_char_mode;
EXPORT int __initialize_lconv_for_unsigned_char(void) {
    __atomic_store_n(&unsigned_char_mode, 1, __ATOMIC_RELEASE);
    return 0;
}

EXPORT const struct conventions *localeconv(void) {
    static const Unit dot[] = {'.',0}, comma[] = {',',0}, empty[] = {0};
    static const Unit dollar[] = {'$',0}, usd[] = {'U','S','D',' ',0}, minus[] = {'-',0};
    static const struct conventions data[6] = {
#define C_NUM ".", "", ""
#define US_NUM ".", ",", "\3"
#define C_MONEY(n) "", "", "", "", "", "", "", {n,n,n,n,n,n,n,n}
#define US_MONEY "USD ", "$", ".", ",", "\3", "", "-", {2,2,1,0,1,0,1,1}
#define WC_MONEY empty, empty, empty, empty, empty, empty
#define WUS_MONEY usd, dollar, dot, comma, empty, minus
        {C_NUM, C_MONEY(127), dot, empty, WC_MONEY},
        {US_NUM, C_MONEY(127), dot, comma, WC_MONEY},
        {C_NUM, US_MONEY, dot, empty, WUS_MONEY},
        {US_NUM, US_MONEY, dot, comma, WUS_MONEY},
        {C_NUM, C_MONEY(255), dot, empty, WC_MONEY},
        {US_NUM, C_MONEY(255), dot, comma, WC_MONEY},
    };
    unsigned snapshot = __atomic_load_n(&active()->categories, __ATOMIC_ACQUIRE);
    unsigned money = (snapshot >> MONETARY) & 1;
    if (!money && __atomic_load_n(&unsigned_char_mode, __ATOMIC_ACQUIRE)) money = 2;
    return data + ((snapshot >> NUMERIC) & 1) + 2 * money;
}

// In the single-byte C and Western code pages, every byte is one character.
// With UTF-8 selected, search only on character boundaries and never copy
// the partial prefix of a character at a byte limit.
static size_t mb_width(const unsigned char *s, size_t limit, int utf8) {
    if (!limit || !*s) return 0;
    if (!utf8 || *s < 0xc2 || *s > 0xf4) return 1;
    size_t width = *s < 0xe0 ? 2 : *s < 0xf0 ? 3 : 4;
    for (size_t i = 1; i < width; ++i) {
        if (i == limit) return 0;
        if ((s[i] & 0xc0) != 0x80) return 1;
    }
    return width;
}

static unsigned mb_packed(const unsigned char *s, size_t n) {
    unsigned code = 0;
    for (size_t i = 0; i < n; ++i) code = (code << 8) | s[i];
    return code;
}

EXPORT unsigned char *_mbschr(const unsigned char *s, unsigned code) {
    if (!s) return NULL;
    int utf8 = _getmbcp() == 65001;
    while (*s) {
        size_t n = mb_width(s, SIZE_MAX, utf8);
        if (mb_packed(s, n) == code) return (unsigned char *)s;
        s += n;
    }
    return code ? NULL : (unsigned char *)s;
}

EXPORT unsigned char *_mbspbrk(const unsigned char *s, const unsigned char *set) {
    if (!s || !set) return NULL;
    int utf8 = _getmbcp() == 65001;
    while (*s) {
        size_t n = mb_width(s, SIZE_MAX, utf8);
        unsigned value = mb_packed(s, n);
        for (const unsigned char *p = set; *p;) {
            size_t width = mb_width(p, SIZE_MAX, utf8);
            if (mb_packed(p, width) == value) return (unsigned char *)s;
            p += width;
        }
        s += n;
    }
    return NULL;
}

EXPORT int _mbsnbcmp(const unsigned char *a, const unsigned char *b, size_t count) {
    if (!count) return 0;
    if (!a || !b) return 0x7fffffff;
    int utf8 = _getmbcp() == 65001;
    while (count) {
        size_t x = mb_width(a, count, utf8), y = mb_width(b, count, utf8);
        if (!x || !y) return (x != 0) - (y != 0);
        unsigned left = mb_packed(a, x), right = mb_packed(b, y);
        if (left != right) return left < right ? -1 : 1;
        a += x;
        b += y;
        count -= x;
    }
    return 0;
}

EXPORT unsigned char *_mbsnbcpy(unsigned char *dst, const unsigned char *s, size_t count) {
    if (!count) return dst;
    if (!dst || !s) return NULL;
    int utf8 = _getmbcp() == 65001;
    size_t i = 0;
    while (i < count && s[i]) {
        size_t n = mb_width(s + i, count - i, utf8);
        if (!n) break;
        for (size_t j = 0; j < n; ++j) {
            dst[i] = s[i];
            ++i;
        }
    }
    while (i < count) dst[i++] = 0;
    return dst;
}
