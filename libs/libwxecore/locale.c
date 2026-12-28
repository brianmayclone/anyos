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
// What corecrt.h shows of a _locale_t, for its own inline functions and for
// other C++ libraries: a pointer to these three, then one to the multibyte part.
typedef struct { const uint16_t *classes; int longest; unsigned code_page; } LocaleInfo;
typedef struct {
    const LocaleInfo *info, *multibyte_info; // only in the snapshots below
    LocaleInfo shown;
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
// Each category owns four bits: the region and whether its text is UTF-8.
// These are the regions that nls.c describes. All of them use code page 1252.
enum { REGION_C, REGION_US, REGION_DE, REGION_GB, REGION = 3, UTF8 = 4, CHOICE = 7 };
static const Unit *const region_names[] = {NULL, u"en-US", u"de-DE", u"en-GB"};
static const struct { const Unit *wide; const char *text; } locale_names[] = {
    {u"C", "C"}, {u"en-US", "en-US"}, {u"de-DE", "de-DE"}, {u"en-GB", "en-GB"},
    {u"C", "C"}, {u"en_US.UTF-8", "en_US.UTF-8"}, {u"de_DE.UTF-8", "de_DE.UTF-8"},
    {u"en_GB.UTF-8", "en_GB.UTF-8"},
};

static unsigned chosen(LocaleState *state, int category) {
    return __atomic_load_n(&state->categories, __ATOMIC_ACQUIRE) >> (4 * category) & CHOICE;
}
static int enabled(LocaleState *state, int category) { return chosen(state, category) != 0; }
static unsigned code_page(LocaleState *state, int category) {
    unsigned choice = chosen(state, category);
    return !choice ? 0 : choice & UTF8 ? 65001 : 1252;
}

// Compares up to the end of name, or up to the dot before a code page.
static const Unit *matches(const Unit *s, const char *name) {
    while (*name) {
        unsigned c = *s++;
        if (c >= 'A' && c <= 'Z') c += 32;
        if (c != (unsigned char)*name++) return NULL;
    }
    return !*s || *s == '.' ? s : NULL;
}

// Tags such as de-DE, the older names with language and country, and an
// optional code page. Returns -1 for a locale or code page that is not there.
static int parse_locale(const Unit *name) {
    static const struct { const char *text; int region; } known[] = {
        {"c", REGION_C}, {"", REGION_US},
        {"en-us", REGION_US}, {"en_us", REGION_US}, {"english_united states", REGION_US},
        {"english", REGION_US}, {"american", REGION_US},
        {"de-de", REGION_DE}, {"de_de", REGION_DE}, {"german_germany", REGION_DE},
        {"german", REGION_DE},
        {"en-gb", REGION_GB}, {"en_gb", REGION_GB}, {"english_united kingdom", REGION_GB},
    };
    if (!*name) return REGION_C;
    for (unsigned i = 0; i < sizeof known / sizeof *known; ++i) {
        const Unit *page = matches(name, known[i].text);
        if (!page) continue;
        if (!*page) return known[i].region;
        if (matches(page + 1, "utf8") || matches(page + 1, "utf-8") || matches(page + 1, "65001"))
            return (known[i].region ? known[i].region : REGION_US) | UTF8;
        if (known[i].region && (matches(page + 1, "1252") || matches(page + 1, "acp")))
            return known[i].region;
        return -1;
    }
    return -1;
}

// The caller holds locale_guard or owns the state alone.
static int select_locale(LocaleState *state, unsigned category, const Unit *name) {
    if (category > TIME) return -1;
    if (name) {
        int choice = parse_locale(name);
        if (choice < 0) return -1;
        unsigned all = 0x111110, mask = category ? 1u << (4 * category) : all;
        unsigned rest = __atomic_load_n(&state->categories, __ATOMIC_ACQUIRE) & ~(mask * 15);
        __atomic_store_n(&state->categories, rest | mask * (unsigned)choice, __ATOMIC_RELEASE);
    }
    return (int)chosen(state, category ? category : CTYPE);
}

static int change_locale(unsigned category, const Unit *name) {
    _lock_locales();
    int choice = select_locale(active(), category, name);
    _unlock_locales();
    return choice;
}
EXPORT const Unit *_wsetlocale(unsigned category, const Unit *name) {
    int choice = change_locale(category, name);
    return choice < 0 ? NULL : locale_names[choice].wide;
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
    int choice = change_locale(category, name ? tmp : NULL);
    return choice < 0 ? NULL : locale_names[choice].text;
}

// _locale_t is a snapshot. Creating a handle must not change the calling
// thread or any other thread's category selection.
EXPORT const uint16_t *__pctype_func(void);
static LocaleState *show(LocaleState *state) {
    if (!state) return NULL;
    state->shown = (LocaleInfo){__pctype_func(), chosen(state, CTYPE) & UTF8 ? 4 : 1, code_page(state, CTYPE)};
    state->info = state->multibyte_info = &state->shown;
    return state;
}
EXPORT LocaleState *_wcreate_locale(unsigned category, const Unit *name) {
    if (!name || category > TIME) return NULL;
    LocaleState *state = allocate(sizeof *state);
    if (state && select_locale(state, category, name) < 0) {
        release(state);
        return NULL;
    }
    return show(state);
}
EXPORT LocaleState *_create_locale(unsigned category, const char *name) {
    Unit tmp[32];
    return name && widen_name(tmp, name) ? _wcreate_locale(category, tmp) : NULL;
}
EXPORT LocaleState *_get_current_locale(void) {
    LocaleState *state = allocate(sizeof *state);
    if (state) copy_settings(state, active());
    return show(state);
}
EXPORT void _free_locale(LocaleState *state) { release(state); }

EXPORT const Unit **___lc_locale_name_func(void) {
    LocaleState *state = active();
    _lock_locales();
    for (unsigned i = COLLATE; i <= TIME; ++i)
        __atomic_store_n(&state->names[i], region_names[chosen(state, i) & REGION], __ATOMIC_RELEASE);
    _unlock_locales();
    return state->names;
}
// For the numbers of printf and strtod. NULL means the locale of the thread.
EXPORT int WxeDecimalPoint(LocaleState *state) {
    return (chosen(state ? state : active(), NUMERIC) & REGION) == REGION_DE ? ',' : '.';
}
EXPORT unsigned ___lc_codepage_func(void) { return code_page(active(), CTYPE); }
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
EXPORT unsigned ___lc_collate_cp_func(void) { return code_page(active(), COLLATE); }
EXPORT int ___mb_cur_max_func(void) { return chosen(active(), CTYPE) & UTF8 ? 4 : 1; }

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
    static const Unit empty[] = {0};
#define C_NUM ".", "", ""
#define US_NUM ".", ",", "\3"
#define DE_NUM ",", ".", "\3"
#define C_MONEY(n) "", "", "", "", "", "", "", {n,n,n,n,n,n,n,n}
#define US_MONEY "USD ", "$", ".", ",", "\3", "", "-", {2,2,1,0,1,0,1,1}
#define DE_MONEY(euro) "EUR ", euro, ",", ".", "\3", "", "-", {2,2,0,1,0,1,1,1}
#define GB_MONEY(pound) "GBP ", pound, ".", ",", "\3", "", "-", {2,2,1,0,1,0,1,1}
#define WC_MONEY empty, empty, empty, empty, empty, empty
#define WUS_MONEY u"USD ", u"$", u".", u",", empty, u"-"
#define WDE_MONEY u"EUR ", u"\x20ac", u",", u".", empty, u"-"
#define WGB_MONEY u"GBP ", u"\xa3", u".", u",", empty, u"-"
#define NUMBERS(money, wide) { \
        {C_NUM, money, u".", empty, wide}, \
        {US_NUM, money, u".", u",", wide}, \
        {DE_NUM, money, u",", u".", wide}}
    // Indexed by the choice for money, then by the format of numbers. The free
    // place of UTF-8 without a region holds C with an unsigned char.
    static const struct conventions data[8][3] = {
        NUMBERS(C_MONEY(127), WC_MONEY),
        NUMBERS(US_MONEY, WUS_MONEY),
        NUMBERS(DE_MONEY("\x80"), WDE_MONEY),
        NUMBERS(GB_MONEY("\xa3"), WGB_MONEY),
        NUMBERS(C_MONEY(255), WC_MONEY),
        NUMBERS(US_MONEY, WUS_MONEY),
        NUMBERS(DE_MONEY("\xe2\x82\xac"), WDE_MONEY),
        NUMBERS(GB_MONEY("\xc2\xa3"), WGB_MONEY),
    };
    static const unsigned char number_format[] = {0, 1, 2, 1};
    LocaleState snapshot = {0};
    copy_settings(&snapshot, active());
    unsigned money = chosen(&snapshot, MONETARY);
    if (!money && __atomic_load_n(&unsigned_char_mode, __ATOMIC_ACQUIRE)) money = UTF8;
    return &data[money][number_format[chosen(&snapshot, NUMERIC) & REGION]];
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
