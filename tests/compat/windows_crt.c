// Test the same leaf functions that WXE installs in its x64 PE DLLs.
#include <assert.h>
#include <stdint.h>
#include <stddef.h>
#include <uchar.h>
#include <string.h>

typedef char16_t W;
#define WIN64 __attribute__((ms_abi))
WIN64 char *test_strstr(const char *, const char *);
WIN64 int test__stricmp(const char *, const char *);
WIN64 int test_tolower(int);
WIN64 int test_toupper(int);
WIN64 uint32_t test_RtlGetVersion(uint32_t *);
WIN64 char *test_strcpy(char *, const char *);
WIN64 char *test_strncpy(char *, const char *, size_t);
WIN64 char *test_strncat(char *, const char *, size_t);
WIN64 char *test_strcat(char *, const char *);
WIN64 float test_ceilf(float);
// This host probe uses one thread. Validate balanced entry and exit here.
// Contention and real Win64 critical sections run in windows_runtime.c.
static unsigned locale_depth;
static void EnterCriticalSection(void *section) {
    assert(section);
    ++locale_depth;
}
static void LeaveCriticalSection(void *section) {
    assert(section && locale_depth);
    --locale_depth;
}
#define WXE_HOST_TEST
#include "../../libs/libwxecore/locale.c"
WIN64 void test_D2D1MakeRotateMatrix(float, uint64_t, float *);
WIN64 void *test_memchr(const void *, int, size_t);
WIN64 void *test_memcpy(void *, const void *, size_t);
WIN64 void *test_memset(void *, int, size_t);
WIN64 int test_memcmp(const void *, const void *, size_t);
WIN64 void *test_memmove(void *, const void *, size_t);
WIN64 char *test_strchr(const char *, int);
WIN64 char *test_strrchr(const char *, int);
WIN64 int test_strcmp(const char *, const char *);
WIN64 size_t test_strlen(const char *);
WIN64 int test_strncmp(const char *, const char *, size_t);
WIN64 size_t test_wcslen(const W *);
WIN64 int test_wcscmp(const W *, const W *);
WIN64 W *test_wcscpy(W *, const W *);
WIN64 W *test_wcsncpy(W *, const W *, size_t);
WIN64 W *test_wcschr(const W *, W);
WIN64 double test__wtof(const W *);
WIN64 W *test_wcscat(W *, const W *);
WIN64 const W *test_PathFindFileNameW(const W *);
WIN64 int16_t test_GetFileTitleW(const W *, W *, uint16_t);
typedef int WIN64 (*EnumProc)(const uint8_t *, const int *, unsigned, uintptr_t);
WIN64 int test_EnumFontFamiliesExW(uintptr_t, const uint8_t *, EnumProc, uintptr_t, unsigned);

static WIN64 int font(const uint8_t *info, const int *metrics, unsigned type, uintptr_t arg) {
    assert(arg == 0x1234567887654321ULL && type == 4);
    assert(metrics[0] == 14 && metrics[1] + metrics[2] == metrics[0]);
    assert(test_wcscmp((const W *)(info + 28), u"Inter") == 0);
    return 17;
}

int main(void) {
    unsigned char src[257], expected[257], actual[257];
    for (unsigned i = 0; i < sizeof src; i++) src[i] = (unsigned char)(i * 43);
    for (unsigned n = 0; n <= 223; n++) {
        memcpy(expected, src, sizeof src);
        memcpy(actual, src, sizeof src);
        memset(expected + 3, 0x1af, n);
        assert(test_memset(actual + 3, 0x1af, n) == actual + 3);
        assert(!memcmp(expected, actual, sizeof expected));
        assert(!test_memcmp(expected + 3, actual + 3, n));
        // Each mismatch position, unsigned ordering and exact end of range.
        for (unsigned j = 0; j < n; ++j) {
            actual[3 + j] ^= 0x80;
            assert(test_memcmp(actual + 3, expected + 3, n) < 0);
            assert(test_memcmp(expected + 3, actual + 3, n) > 0);
            assert(!test_memcmp(expected + 3, actual + 3, j));
            actual[3 + j] ^= 0x80;
        }
        for (int delta = -15; delta <= 15; delta++) {
            unsigned to = 16 + delta;
            memcpy(expected, src, sizeof src);
            assert(test_memcpy(actual, src, sizeof src) == actual);
            memmove(expected + to, expected + 16, n);
            assert(test_memmove(actual + to, actual + 16, n) == actual + to);
            assert(!memcmp(expected, actual, sizeof expected));
        }
    }
    for (int c = -1; c < 256; c++) {
        assert(test_tolower(c) == (c >= 'A' && c <= 'Z' ? c + 32 : c));
        assert(test_toupper(c) == (c >= 'a' && c <= 'z' ? c - 32 : c));
    }
    assert(test_ceilf(-1.5f) == -1 && test_ceilf(1.1f) == 2 && test_ceilf(42) == 42);
    const uint16_t *classes = __pctype_func();
    assert(!classes[-1] && classes['a'] == 0x182 && classes['Z'] == 0x101);
    assert((classes['0'] & 4) && (classes[' '] & 8) && !classes[255]);
    _lock_locales();
    assert(!___lc_locale_name_func()[5]);
    assert(test_setlocale(0, "C")[0] == 'C' && !test_setlocale(6, ""));
    assert(test_wcscmp(_wsetlocale(0, NULL), u"C") == 0);
    assert(!_wsetlocale(0, u"unsupported"));
    assert(test_setlocale(0, "en_US.UTF-8"));
    assert(___lc_codepage_func() == 65001 && ___mb_cur_max_func() == 4);
    assert(test_wcscmp(___lc_locale_name_func()[2], u"en-US") == 0);
    assert(test_localeconv()->thousands[0] == ',' && test_localeconv()->currency[0] == '$');
    assert(_wsetlocale(4, u"C") && !test_localeconv()->thousands[0]);
    assert(test_localeconv()->currency[0] == '$' && ___lc_collate_cp_func() == 65001);
    assert(test_setlocale(0, "C") && ___mb_cur_max_func() == 1 && !___lc_locale_name_func()[2]);
    // A regional locale uses its ANSI code page, unless its name asks for UTF-8.
    assert(!strcmp(test_setlocale(0, "en-US"), "en-US") && ___lc_codepage_func() == 1252);
    assert(___mb_cur_max_func() == 1 && test_localeconv()->thousands[0] == ',');
    assert(!strcmp(test_setlocale(0, "German_Germany.1252"), "de-DE"));
    assert(test_wcscmp(___lc_locale_name_func()[1], u"de-DE") == 0);
    assert(test_localeconv()->decimal[0] == ',' && !strcmp(test_localeconv()->currency, "\x80"));
    assert(test_setlocale(4, "C") && test_localeconv()->decimal[0] == '.');
    assert(!strcmp(test_localeconv()->iso, "EUR ") && test_localeconv()->wcurrency[0] == 0x20ac);
    assert(!strcmp(test_setlocale(0, "de-DE.utf8"), "de_DE.UTF-8") && ___mb_cur_max_func() == 4);
    assert(!strcmp(test_localeconv()->currency, "\xe2\x82\xac"));
    assert(!strcmp(test_setlocale(0, "en-GB"), "en-GB") && test_localeconv()->wcurrency[0] == 0xa3);
    assert(!test_setlocale(0, "en-GBx") && !test_setlocale(0, "xx-YY") && !test_setlocale(0, "en-US.932"));
    assert(!strcmp(test_setlocale(0, NULL), "en-GB") && test_setlocale(0, "C"));
    LocaleState *utf8 = _create_locale(2, ".utf8");
    assert(utf8 && enabled(utf8, 2) && !enabled(utf8, 1));
    assert(!___lc_codepage_func() && _configthreadlocale(1) == 2);
    assert(test_setlocale(0, ".utf8") && ___lc_codepage_func() == 65001);
    assert(!_setmbcp(-2) && !_getmbcp() && !_setmbcp(-3) && !_getmbcp());
    assert(!_setmbcp(-4) && _getmbcp() == 65001);
    assert(_setmbcp(99999) == -1 && _getmbcp() == 65001);
    LocaleState *saved = _get_current_locale();
    assert(_configthreadlocale(2) == 1 && !___lc_codepage_func());
    assert(saved && saved->multibyte == 65001 && !_getmbcp() && enabled(saved, 2) && enabled(saved, 1));
    _free_locale(utf8);
    _free_locale(saved);
    assert(test_localeconv()->digits[0] == 127);
    assert(!__initialize_lconv_for_unsigned_char());
    assert(test_localeconv()->digits[7] == 255);
    assert(test_setlocale(3, ".utf8") && test_localeconv()->digits[0] == 2);
    assert(test_setlocale(3, "C") && test_localeconv()->digits[0] == 255);
    _unlock_locales();
    assert(!locale_depth);
    float m[6];
    test_D2D1MakeRotateMatrix(90, 0x4040000040000000ULL, m); // center (2, 3)
    assert(m[0] > -1e-5f && m[0] < 1e-5f && m[1] == 1 && m[2] == -1);
    assert(m[4] == 5 && m[5] == 1);
    const unsigned char bytes[] = {17, 0, 255, 17};
    assert(!test_memchr(NULL, 17, 0));
    assert(!test_memchr(bytes, 255, 2));
    assert(test_memchr(bytes, -1, 4) == bytes + 2);
    assert(test_memchr(bytes, 17, 4) == bytes);
    W s[16] = u"abcdefghijk";
    assert(test_wcslen(u"\U0001f602") == 2);
    assert(test_wcscmp(u"日", u"abc") > 0);
    assert(test_wcscmp(u"ab", u"abc") < 0);
    assert(test_wcscmp(u"", u"") == 0);
    assert(test_wcsncpy(s, u"a", 5) == s);
    assert(s[0] == u'a' && !s[1] && !s[4] && s[5] == u'f');
    assert(test_wcscpy(s, u"abc") == s);
    assert(test_wcschr(s, 0) == s + 3);
    assert(test_wcschr(s, u'c') == s + 2);
    assert(!test_wcschr(s, u'd'));
    assert(test_wcscat(s, u"def") == s);
    assert(test_wcscmp(s, u"abcdef") == 0);
    const W *path = u"C:\\Users\\Test\\notes.txt";
    assert(test_wcscmp(test_PathFindFileNameW(path), u"notes.txt") == 0);
    assert(test_GetFileTitleW(path, s, 9) == 10);
    assert(test_wcscmp(s, u"abcdef") == 0);
    assert(test_GetFileTitleW(path, s, 10) == 0);
    assert(test_wcscmp(s, u"notes.txt") == 0);
    assert(test_GetFileTitleW(u"/tmp/Ä", s, 16) == 0);
    assert(test_wcscmp(s, u"Ä") == 0);
    assert(test_GetFileTitleW(u"", s, 16) < 0);
    uint8_t filter[92] = {[23] = 1};
    assert(test_EnumFontFamiliesExW(1, filter, font, 0x1234567887654321ULL, 0) == 17);
    filter[28] = 'Z';
    assert(test_EnumFontFamiliesExW(1, filter, font, 0, 0) == 0);
    assert(test__wtof(u"\t -12.25abc") == -12.25);
    assert(test__wtof(u"+1.25e2") == 125.0);
    assert(test__wtof(u"123E-1") == 12.3);
    assert(test__wtof(u"") == 0);
    char bounded[8] = {'x', 0, '!', '!', '!', '!', '!', '!'};
    assert(test_strncat(bounded, "abc", 0) == bounded && !bounded[1]);
    assert(test_strncat(bounded, "abc", 2) == bounded);
    assert(bounded[1] == 'a' && bounded[2] == 'b' && !bounded[3] && bounded[4] == '!');
    assert(test_strncat(bounded, "z", 3) == bounded);
    assert(bounded[3] == 'z' && !bounded[4] && bounded[5] == '!');
    char text[16];
    test_strcpy(text, "123456");
    assert(test_strncpy(text, "x", 5) == text);
    assert(text[0] == 'x' && !text[1] && !text[4] && text[5] == '6');
    assert(test_strncpy(text, "abcdef", 5) == text && text[4] == 'e' && text[5] == '6');
    assert(test_strncpy(text, "", 0) == text && text[0] == 'a');
    assert(test_strcpy(text, "aba") == text);
    assert(test_strcat(text, "ca") == text);
    assert(test_strcmp(text, "abaca") == 0);
    assert(test_strcmp("abc", "ab") > 0 && test_strcmp("a", "aa") < 0);
    assert(test_strcmp("\xff", "a") > 0);
    assert(test_strchr(text, 'a') == text && test_strrchr(text, 'a') == text + 4);
    assert(test_strchr(text, 0) == text + 5 && test_strrchr(text, 0) == text + 5);
    assert(!test_strchr(text, 'd') && !test_strrchr(text, 'd'));
    assert(test_strstr(text, "aca") == text + 2 && !test_strstr(text, "abaca!"));
    assert(test_strstr(text, "") == text);
    assert(test__stricmp("ABAcA", text) == 0 && test__stricmp("Z", "a") > 0);
    uint32_t version[71] = {284};
    assert(test_RtlGetVersion(version) == 0 && version[1] == 10 && version[3] == 19041);
    version[0] = 4;
    assert(test_RtlGetVersion(version) != 0);
    assert(test_strlen("hello") == 5);
    assert(test_strncmp("a", "ab", 1) == 0);
    assert(test_strncmp("abc", "abd", 3) < 0);
}
