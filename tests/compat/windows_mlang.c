// SPDX-License-Identifier: MIT
// MLang object, conversions and an XML reader that uses them. Exit code 0
// means success, any other number names the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uint8_t B;
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(U);
IMPORT U GetLastError(void);
IMPORT int IsValidCodePage(U);
IMPORT int MultiByteToWideChar(U, U, const char *, int, W *, int);
IMPORT int WideCharToMultiByte(U, U, const W *, int, char *, int, const char *, int *);
IMPORT int CoInitializeEx(void *, U);
IMPORT int CoCreateInstance(const U *, void *, U, const U *, void **);
IMPORT int CreateStreamOnHGlobal(void *, int, void **);
IMPORT void SysFreeString(W *);
IMPORT int CreateXmlReader(const U *, void **, void *);
IMPORT int Rfc1766ToLcidA(U *, const char *);
IMPORT int LcidToRfc1766A(U, char *, int);
IMPORT int ConvertINetString(U *, U, U, const void *, U *, void *, U *);
typedef struct { U flags, page, family; W text[64], web[50], header[50], body[50], fixed[32], proportional[32]; B charset; } Page;
typedef struct { U page, internet; W name[50]; } Charset;
typedef struct { U language, page; int percent, confidence; } Detected;
typedef struct { U lcid; W name[6], text[32]; } Locale;
#define CALL(object, slot, ...) ((int (*)(void *, ...))(*(void ***)(object))[slot])(object, ##__VA_ARGS__)
#define CHECK(code, ...) do { if (!(__VA_ARGS__)) ExitProcess(code); } while (0)
static const U class_id[] = {0x275c23e2, 0x11d03747, 0xaa00ea9f, 0x46863f00}, v2[] = {0xdccfc164, 0x11d22b38, 0xc000ecb7, 0x9a5d8f4f};
static const U reader_id[] = {0x7279fc81, 0x4095709d, 0xfe693db6, 0x30900d4b};
_Static_assert(sizeof(Page) == 572, "MIMECPINFO");

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void names(void *ml) {
    static Page page;
    Charset set;
    U n = 0, lcid = 0;
    W *text = 0;
    char narrow[16];
    CHECK(10, !CALL(ml, 3, &n) && n > 30);
    CHECK(11, !CALL(ml, 4, 1251, 0x409, &page) && page.page == 1251 && page.charset == 204 && same(page.web, L"windows-1251"));
    CHECK(12, CALL(ml, 4, 4711, 0x409, &page) < 0);
    CHECK(13, !CALL(ml, 5, 28605, &n) && n == 1252);
    CHECK(14, !CALL(ml, 7, L"ISO-8859-2", &set) && set.internet == 28592 && set.page == 1250);
    CHECK(15, !CALL(ml, 7, L"latin1", &set) && set.internet == 28591 && CALL(ml, 7, L"nonsense", &set) < 0);
    CHECK(16, !CALL(ml, 8, 1250, 65001) && CALL(ml, 8, 4711, 65001) == 1);
    CHECK(17, !CALL(ml, 13, 0x407, &text) && same(text, L"de-de"));
    SysFreeString(text);
    CHECK(18, !CALL(ml, 14, &lcid, L"en-US") && lcid == 0x409 && !Rfc1766ToLcidA(&lcid, "de-de") && lcid == 0x407);
    CHECK(19, !LcidToRfc1766A(0x40c, narrow, sizeof narrow) && narrow[0] == 'f' && narrow[3] == 'f' && !narrow[5]);
}
static void text(void *ml) {
    W wide[16];
    B bytes[32];
    U mode = 0, used = 4, size = 16;
    CHECK(20, !CALL(ml, 10, &mode, 1252, "\x80uro", &used, wide, &size) && used == 4 && size == 4 && wide[0] == 0x20ac);
    used = 3, size = 0;
    CHECK(21, !CALL(ml, 10, &mode, 1251, "\xcf\xf0\xe8", &used, 0, &size) && size == 3);
    // A split UTF-8 sequence stays with the caller.
    used = 3, size = 16;
    CHECK(22, !CALL(ml, 10, &mode, 65001, "a\xe2\x82", &used, wide, &size) && used == 1 && size == 1);
    used = ~0u, size = 32;
    CHECK(23, !CALL(ml, 11, &mode, 28592, L"\u0141\u20ac", &used, bytes, &size) && used == 2 && size == 2 && bytes[0] == 0xa3 && bytes[1] == '?');
    used = 2, size = 32;
    CHECK(24, !CALL(ml, 20, &mode, 28592, L"\u0141\u20ac", &used, bytes, &size, 2, 0) && size == 8 && bytes[1] == '&' && bytes[3] == '8' && bytes[7] == ';');
    used = 2, size = 32;
    CHECK(25, !ConvertINetString(&mode, 1251, 65001, "\xcf\xf0", &used, bytes, &size) && size == 4 && bytes[0] == 0xd0 && bytes[1] == 0x9f);
    used = 2, size = 1;
    CHECK(26, CALL(ml, 9, &mode, 1251, 65001, "\xcf\xf0", &used, bytes, &size) < 0);
}
static void kernel(void) {
    W wide[8] = {0};
    char bytes[8] = {0};
    int used = 7;
    CHECK(60, IsValidCodePage(28591) && IsValidCodePage(437) && !IsValidCodePage(1200) && !IsValidCodePage(42));
    CHECK(61, MultiByteToWideChar(28592, 0, "\xa3x", -1, 0, 0) == 3 && MultiByteToWideChar(28592, 0, "\xa3x", 2, wide, 8) == 2);
    CHECK(62, wide[0] == 0x141 && wide[1] == 'x' && !wide[2]);
    CHECK(63, !MultiByteToWideChar(1251, 0, "abc", 3, wide, 2) && GetLastError() == 122 && wide[1] == 'b');
    CHECK(64, !MultiByteToWideChar(28596, 8, "\xa1", 1, wide, 8) && GetLastError() == 1113);
    CHECK(65, WideCharToMultiByte(1251, 0, L"\u041f\u0141\xd83d\xde00z", -1, bytes, 8, "*", &used) == 5 && used == 1);
    CHECK(66, bytes[0] == (char)0xcf && bytes[1] == '*' && bytes[2] == '*' && bytes[3] == 'z' && !bytes[4]);
    CHECK(67, WideCharToMultiByte(65001, 0, L"\u20ac", 1, bytes, 8, 0, 0) == 3 && MultiByteToWideChar(0, 0, "\x80", 1, wide, 8) == 1 && wide[0] == 0x20ac);
    CHECK(68, !WideCharToMultiByte(4711, 0, L"a", 1, bytes, 8, 0, 0) && GetLastError() == 87);
}
static void detection(void *ml) {
    Detected d;
    int size = 5, count = 1;
    CHECK(30, !CALL(ml, 22, 0, 0, "plain", &size, &d, &count) && count == 1 && d.page == 20127);
    size = 4;
    CHECK(31, !CALL(ml, 22, 0, 0, "x\xc3\xa4y", &size, &d, &count) && d.page == 65001);
    size = 3;
    CHECK(32, !CALL(ml, 22, 0, 1250, "x\xe4y", &size, &d, &count) && d.page == 1250 && d.confidence < 100);
    size = 41;
    CHECK(33, !CALL(ml, 22, 8, 0, "<meta content='text/html; charset=koi8-r'", &size, &d, &count) && d.page == 20866);
}
static void lists(void *ml) {
    static Page pages[2];
    Locale locale;
    void *list, *copy;
    U n = 0, total;
    int german = 0;
    CHECK(40, !CALL(ml, 6, 0, 0x409, &list) && !CALL(list, 4, 2, pages, &n) && n == 2 && pages[0].page != pages[1].page);
    CHECK(41, !CALL(list, 3, &copy) && !CALL(copy, 4, 1, pages, 0) && CALL(copy, 6, 1000) == 1 && CALL(copy, 4, 1, pages, &n) == 1 && !n);
    CHECK(42, !CALL(copy, 2) && !CALL(list, 5) && !CALL(ml, 3, &total) && !CALL(list, 6, total) && !CALL(list, 2));
    CHECK(43, !CALL(ml, 15, 0x409, &list));
    while (!CALL(list, 4, 1, &locale, &n)) german |= locale.lcid == 0x407 && same(locale.name, L"de-de");
    CHECK(44, german && !CALL(list, 2));
}
static int feed(void *reader, const char *s) {
    void *stream;
    U n = 0, done;
    uint64_t zero;
    while (s[n]) ++n;
    if (CreateStreamOnHGlobal(0, 1, &stream) || CALL(stream, 4, s, n, &done) || CALL(stream, 5, (uint64_t)0, 0, &zero)) return 0;
    int hr = CALL(reader, 3, stream);
    CALL(stream, 2);
    return !hr;
}
static void xml(void *ml) {
    static const char old[] = "<?xml version=\"1.0\" encoding=\"windows-1251\"?><a>\xcf\xf0</a>";
    void *reader, *back = 0;
    const W *value;
    U type, n;
    CHECK(50, !CreateXmlReader(reader_id, &reader, 0) && feed(reader, old) && CALL(reader, 6, &type) < 0);
    CHECK(51, !CALL(reader, 5, 0, ml) && !CALL(reader, 4, 0, &back) && back == ml && feed(reader, old));
    CHECK(52, !CALL(reader, 6, &type) && type == 17 && !CALL(reader, 6, &type) && type == 1 && !CALL(reader, 6, &type) && type == 3);
    CHECK(53, !CALL(reader, 16, &value, &n) && n == 2 && value[0] == 0x41f && value[1] == 0x440);
    CHECK(54, feed(reader, "<?xml version='1.0' encoding='nonsense'?><a/>") && CALL(reader, 6, &type) < 0);
    CHECK(55, feed(reader, "<?xml version='1.0' encoding='utf-8'?><a/>") && !CALL(reader, 6, &type) && type == 17);
    CALL(reader, 2);
}
void start(void) {
    void *ml;
    CHECK(1, CoInitializeEx(0, 2) >= 0);
    CHECK(2, !CoCreateInstance(class_id, 0, 0x17, v2, &ml) && ml);
    names(ml);
    text(ml);
    detection(ml);
    kernel();
    lists(ml);
    xml(ml);
    CALL(ml, 2);
    ExitProcess(0);
}
