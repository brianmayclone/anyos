// SPDX-License-Identifier: MIT
// Names newer programs take from ucrtbase.dll: searching a folder with
// _findfirst64, functions with a locale and what _locale_t shows, characters of
// several bytes, logb.
// The exit code is the line of the failed check. PE32+.
#include <stddef.h>
#include <stdint.h>
#define API __declspec(dllimport)
typedef struct { unsigned value; uint16_t left, width; } State;
typedef struct { unsigned attributes; int64_t created, accessed, written, size; char name[260]; } Found;
API void ExitProcess(unsigned);
API unsigned GetWindowsDirectoryA(char *, unsigned);
API int *_errno(void);
API intptr_t _findfirst64(const char *, Found *);
API int _findnext64(intptr_t, Found *), _findclose(intptr_t);
API int64_t _strtoi64_l(const char *, char **, int, void *);
API uint64_t _strtoui64_l(const char *, char **, int, void *);
API int _towlower_l(uint16_t, void *), _iswspace_l(uint16_t, void *), _iswlower_l(uint16_t, void *);
API int _iswcntrl_l(uint16_t, void *), iswlower(uint16_t), _strcoll_l(const char *, const char *, void *);
API int mblen(const char *, size_t), _putenv(const char *);
API char *getenv(const char *), *_ui64toa(uint64_t, char *, int);
API size_t mbsrtowcs(wchar_t *, const char **, size_t, State *);
API double logb(double);
// The start of _locale_t, as corecrt.h has it.
typedef struct { struct { const uint16_t *classes; int longest; unsigned page; } *info; void *multibyte; } Locale;
API Locale *_create_locale(int, const char *), *_get_current_locale(void);
API void _free_locale(Locale *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
int _fltused;

static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
void start(void) {
    // A search ends, and finds the folder of the system in it
    static char pattern[300];
    static Found found;
    unsigned n = GetWindowsDirectoryA(pattern, 260), files = 0, system = 0;
    pattern[n] = '\\', pattern[n + 1] = '*', pattern[n + 2] = 0;
    intptr_t search = _findfirst64(pattern, &found);
    CHECK(search != -1);
    do {
        CHECK(found.name[0] && ++files < 100000);
        system |= (found.attributes & 16) && same(found.name, "System32");
    } while (!_findnext64(search, &found));
    CHECK(*_errno() == 2);
    CHECK(system);
    CHECK(!_findclose(search));
    CHECK(_findfirst64("C:\\no such folder\\*", &found) == -1);

    char *end;
    CHECK(_strtoi64_l("-12x", &end, 10, NULL) == -12 && *end == 'x');
    CHECK(_strtoui64_l("ffffffffffffffff", NULL, 16, NULL) == UINT64_MAX);
    CHECK(_towlower_l('A', NULL) == 'a' && _iswspace_l(' ', NULL) && !_iswspace_l('a', NULL));
    CHECK(_iswlower_l('q', NULL) && !_iswlower_l('Q', NULL) && iswlower('z') && !iswlower('{'));
    CHECK(_iswcntrl_l('\n', NULL) && _iswcntrl_l(127, NULL) && !_iswcntrl_l('a', NULL));
    CHECK(_strcoll_l("a", "b", NULL) < 0 && !_strcoll_l("a", "a", NULL));
    char digits[32];
    CHECK(same(_ui64toa(UINT64_MAX, digits, 10), "18446744073709551615"));
    CHECK(!_putenv("ANYOS_NAMES=yes") && getenv("ANYOS_NAMES") && same(getenv("ANYOS_NAMES"), "yes"));

    const char *text = "abc";
    wchar_t wide[8];
    State state = {0};
    CHECK(mblen("abc", 3) == 1 && !mblen("", 1) && !mblen(NULL, 0) && mblen("a", 0) == -1);
    CHECK(mbsrtowcs(NULL, &text, 0, &state) == 3 && *text == 'a');
    CHECK(mbsrtowcs(wide, &text, 2, &state) == 2 && wide[1] == 'b' && *text == 'c');
    CHECK(mbsrtowcs(wide, &text, 8, &state) == 1 && wide[0] == 'c' && !wide[1] && !text);

    Locale *plain = _create_locale(0, "C"), *utf8 = _create_locale(0, "en_US.UTF-8"), *now = _get_current_locale();
    CHECK(plain && plain->info && plain->info->longest == 1 && !plain->info->page);
    CHECK(plain->info->classes['A'] & 1 && plain->info->classes['7'] & 4 && !(plain->info->classes['a'] & 1));
    CHECK(utf8 && utf8->info->longest == 4 && utf8->info->page == 65001);
    CHECK(now && now->info && now->info->longest == 1 && !_create_locale(0, "nowhere"));
    _free_locale(plain), _free_locale(utf8), _free_locale(now);

    CHECK(logb(8) == 3 && logb(-.75) == -1 && logb(0x1p-1074) == -1074 && logb(0x1.8p-1023) == -1023);
    CHECK(logb(0) == -__builtin_inf() && logb(-__builtin_inf()) == __builtin_inf());
    ExitProcess(0);
}
