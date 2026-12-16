// Test the same leaf functions that WXE installs in its x64 PE DLLs.
#include <assert.h>
#include <stdint.h>
#include <stddef.h>
#include <uchar.h>

typedef char16_t W;
#define WIN64 __attribute__((ms_abi))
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
    assert(test_wcscmp((const W *)(info + 28), u"SF Pro") == 0);
    return 17;
}

int main(void) {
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
    assert(test_strlen("hello") == 5);
    assert(test_strncmp("a", "ab", 1) == 0);
    assert(test_strncmp("abc", "abd", 3) < 0);
}
