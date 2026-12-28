// SPDX-License-Identifier: MIT
// Text helpers of shlwapi: searching, comparing, sizes for people, short paths.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t u16; typedef uint32_t u32; typedef uintptr_t H;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(u32);
API char *__stdcall StrChrA(const char *, u16);
API char *__stdcall StrChrIA(const char *, u16);
API u16 *__stdcall StrChrIW(const u16 *, u16);
API char *__stdcall StrRChrA(const char *, const char *, u16);
API char *__stdcall StrStrA(const char *, const char *);
API int __stdcall StrSpnA(const char *, const char *);
API int __stdcall StrCSpnW(const u16 *, const u16 *);
API int __stdcall StrCmpNA(const char *, const char *, int);
API int __stdcall StrCmpNIA(const char *, const char *, int);
API int __stdcall StrCmpNIW(const u16 *, const u16 *, int);
API int __stdcall StrTrimA(char *, const char *);
API int __stdcall StrCmpLogicalW(const u16 *, const u16 *);
API u16 *__stdcall StrFormatByteSizeW(int64_t, u16 *, u32);
API char *__stdcall StrFormatByteSizeA(u32, char *, u32);
API int __stdcall StrFormatByteSizeEx(uint64_t, u32, u16 *, u32);
API u16 *__stdcall StrFormatKBSizeW(int64_t, u16 *, u32);
API int __stdcall PathCompactPathW(H, u16 *, u32);
API u16 *__stdcall PathSkipRootW(const u16 *);
#ifdef _M_X64
API int __stdcall PathCchRemoveExtension(u16 *, size_t);
API void __stdcall RtlGetNtVersionNumbers(u32 *, u32 *, u32 *);
#endif
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int same(const u16 *a, const u16 *b) { while (*a && *a == *b) ++a, ++b; return *a == *b; }
static int same_a(const char *a, const char *b) { while (*a && *a == *b) ++a, ++b; return *a == *b; }
static u16 out[64];
static const u16 *size(int64_t n) { return StrFormatByteSizeW(n, out, 64); }
static const u16 *kilo(int64_t n) { return StrFormatKBSizeW(n, out, 64); }

void start(void) {
    static const char text[] = "One, two, One";
    CHECK(StrChrA(text, 't') == text + 5 && !StrChrA(text, 'T') && !StrChrA(NULL, 'a'));
    CHECK(StrChrIA(text, 'T') == text + 5);
    CHECK(StrChrIW(L"abC", 'c') && !StrChrIW(L"abC", 'd'));
    CHECK(StrRChrA(text, NULL, 'O') == text + 10 && StrRChrA(text, text + 5, 'O') == text);
    CHECK(StrStrA(text, "two") == text + 5 && !StrStrA(text, "Two"));
    CHECK(StrSpnA("aabc", "ab") == 3 && StrSpnA("xyz", "ab") == 0);
    CHECK(StrCSpnW(L"abc;d", L";,") == 3 && StrCSpnW(L"abc", L";") == 3);
    CHECK(StrCmpNA("abX", "abY", 2) == 0 && StrCmpNA("abX", "abY", 3) < 0 && StrCmpNA("b", "a", 9) > 0);
    CHECK(StrCmpNIA("ABx", "abX", 3) == 0 && StrCmpNIW(L"ABc", L"abD", 3) < 0);

    static char trim[] = "  a b \t";
    CHECK(StrTrimA(trim, " \t") && same_a(trim, "a b"));
    CHECK(!StrTrimA(trim, " \t"));
    static char blank[] = "   ";
    CHECK(StrTrimA(blank, " ") && !*blank);

    CHECK(StrCmpLogicalW(L"file2", L"file10") < 0 && StrCmpLogicalW(L"file10", L"file2") > 0);
    CHECK(StrCmpLogicalW(L"File7.txt", L"file7.TXT") == 0);
    CHECK(StrCmpLogicalW(L"a99999999999999999999", L"a100000000000000000000") < 0);
    CHECK(StrCmpLogicalW(L"a1b2", L"a1b10") < 0 && StrCmpLogicalW(L"1", L"a") < 0 && StrCmpLogicalW(L"_a", L"1a") < 0);

    // The examples of the documentation.
    CHECK(same(size(532), L"532 bytes") && same(size(1340), L"1.30 KB") && same(size(23506), L"22.9 KB"));
    CHECK(same(size(2400016), L"2.28 MB") && same(size(2400000000), L"2.23 GB"));
    CHECK(same(size(123ll << 40), L"123 TB") && same(size(0), L"0 bytes"));
    char narrow[16];
    CHECK(same_a(StrFormatByteSizeA(1340, narrow, sizeof narrow), "1.30 KB"));
    CHECK(StrFormatByteSizeEx(2047, 1, out, 64) == 0 && same(out, L"2.00 KB"));
    CHECK(StrFormatByteSizeEx(2047, 2, out, 64) == 0 && same(out, L"1.99 KB"));
    CHECK(StrFormatByteSizeEx(2047, 3, out, 64) == (int)0x80070057 && StrFormatByteSizeEx(2047, 1, out, 3) == (int)0x8007007a);
    CHECK(same(kilo(532), L"1 KB") && same(kilo(1340), L"2 KB") && same(kilo(23506), L"23 KB"));
    CHECK(same(kilo(2400016), L"2,344 KB") && same(kilo(0), L"0 KB") && same(kilo(1000ll * 1000 * 1024), L"1,000,000 KB"));

    static u16 path[260] = L"C:\\one\\two\\three\\four\\five\\name.txt", whole[260];
    for (int i = 0; i < 260; ++i) whole[i] = path[i];
    CHECK(PathCompactPathW(0, path, 5000) && same(path, whole));
    CHECK(PathCompactPathW(0, path, 150) && !same(path, whole));
    int n = 0, dots = 0;
    for (; path[n]; ++n) dots += path[n] == '.';
    CHECK(n < 35 && dots == 4 && same(path + n - 9, L"\\name.txt"));

    static const u16 share[] = L"\\\\server\\share\\x", drive[] = L"C:\\x", local[] = L"\\x";
    CHECK(PathSkipRootW(drive) == drive + 3 && PathSkipRootW(local) == local + 1 && !PathSkipRootW(L"x\\y"));
    CHECK(PathSkipRootW(share) == share + 15);
#ifdef _M_X64
    static u16 name[] = L"C:\\a.b\\file.txt";
    CHECK(PathCchRemoveExtension(name, 16) == 0 && same(name, L"C:\\a.b\\file"));
    CHECK(PathCchRemoveExtension(name, 16) == 1 && PathCchRemoveExtension(name, 3) == (int)0x80070057);
    u32 major = 0, build = 0;
    RtlGetNtVersionNumbers(&major, NULL, &build);
    CHECK(major >= 6 && (build & 0xf0000000u) == 0xf0000000u && (build & 0xffff) > 6000);
#endif
    ExitProcess(0);
}
