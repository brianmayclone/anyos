// SPDX-License-Identifier: MIT
// Unicode normalization, folding, local memory, win.ini and dates in the ANSI
// code page. Exit code 0, or the number of the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct { W year, month, weekday, day, hour, minute, second, thousandth; } Time;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U GetLastError(void);
API int NormalizeString(U, const W *, int, W *, int);
API int IsNormalizedString(U, const W *, int);
API int FoldStringW(U, const W *, int, W *, int);
API void *LocalAlloc(U, size_t);
API void *LocalLock(void *);
API int LocalUnlock(void *);
API size_t LocalSize(void *);
API U LocalFlags(void *);
API void *LocalFree(void *);
API U GetProfileStringA(const char *, const char *, const char *, char *, U);
API U GetProfileStringW(const W *, const W *, const W *, W *, U);
API int GetDateFormatA(U, U, const Time *, const char *, char *, int);
API int GetTimeFormatA(U, U, const Time *, const char *, char *, int);
API int VirtualLock(void *, size_t);
API int GetStringScripts(U, const W *, int, W *, int);
API int VerifyScripts(U, const W *, int, const W *, int);
API int FindPackagesByPackageFamily(const W *, U, U *, W **, U *, W *, U *);
API int EnumCalendarInfoA(int(__stdcall *)(const char *), U, U, U);
API int QueueUserAPC2(void(__stdcall *)(uintptr_t), void *, uintptr_t, U);
API U SleepEx(U, int);
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
static int same(const void *a, const void *b, int bytes) {
    const char *x = a, *y = b;
    while (bytes && *x == *y) ++x, ++y, --bytes;
    return !bytes;
}
#define GIVES(n, text) (n == (int)(sizeof(text) / 2 - 1) && same(out, text, (int)sizeof(text) - 2))
static U count, calendars;
static uintptr_t apcs;
static int __stdcall calendar(const char *name) { return calendars += name[0] == 'G', 1; }
static void __stdcall apc(uintptr_t data) { apcs = data; }
void mainCRTStartup(void) {
    W out[64];
    char small[64];
    int n = NormalizeString(2, L"\u00c5\u1e69", 2, out, 64);
    CHECK(1, GIVES(n, L"A\u030as\u0323\u0307"));
    n = NormalizeString(1, L"s\u0307\u0323 \u1112\u1161\u11ab", 7, out, 64);
    CHECK(2, GIVES(n, L"\u1e69 \ud55c"));
    n = NormalizeString(5, L"\ufb01 \u2460\u2126", 4, out, 64);
    CHECK(3, GIVES(n, L"fi 1\u03a9"));
    n = NormalizeString(6, L"\uff21\u00c4", 2, out, 64);
    CHECK(4, GIVES(n, L"AA\u0308"));
    CHECK(5, NormalizeString(1, L"abc", -1, out, 64) == 4 && !out[3] && !GetLastError());
    static const W half[] = {'a', 'b', 0xd800, 'c'};
    CHECK(6, NormalizeString(1, half, 4, out, 64) == -2 && GetLastError() == 1113);
    CHECK(7, NormalizeString(2, L"\u00c4", 1, out, 1) < 0 && GetLastError() == 122);
    CHECK(8, NormalizeString(2, L"\u00c4", 1, 0, 0) >= 2 && !NormalizeString(3, L"a", 1, out, 64) && GetLastError() == 87);
    CHECK(9, IsNormalizedString(1, L"\u00c4b", -1) && !IsNormalizedString(1, L"A\u0308", 2) && !GetLastError());
    CHECK(10, !IsNormalizedString(1, half, 4) && GetLastError() == 1113);

    n = FoldStringW(0x40, L"\u00c4", 1, out, 64);
    CHECK(20, GIVES(n, L"A\u0308"));
    n = FoldStringW(0x20, L"A\u0308", 2, out, 64);
    CHECK(21, GIVES(n, L"\u00c4"));
    n = FoldStringW(0x80, L"\u0663\u00b2", 2, out, 64);
    CHECK(22, GIVES(n, L"32"));
    n = FoldStringW(0x2000, L"\u00e6\u00df", 2, out, 64);
    CHECK(23, GIVES(n, L"aess") && !FoldStringW(0x60, L"a", 1, out, 64) && GetLastError() == 1004);

    char *memory = LocalAlloc(0x42, 40); // LHND
    CHECK(30, memory && LocalLock(memory) == memory && !memory[39] && LocalSize(memory) >= 40 && !LocalFlags(memory));
    CHECK(31, !LocalUnlock(memory) && !LocalFree(memory) && VirtualLock(out, sizeof out));
    CHECK(40, GetProfileStringA("no such section", "key", "fallback", small, 64) == 8 && same(small, "fallback", 9));
    CHECK(41, GetProfileStringW(L"no such section", L"key", L"other", out, 64) == 5 && same(out, L"other", 12));
    const Time t = {2026, 12, 1, 28, 9, 5, 7, 0};
    CHECK(50, GetDateFormatA(0x407, 0, &t, "dd.MM.yyyy", small, 64) == 11 && same(small, "28.12.2026", 11));
    CHECK(51, GetTimeFormatA(0x407, 0, &t, "HH:mm:ss", small, 64) == 9 && same(small, "09:05:07", 9));
    CHECK(52, !GetDateFormatA(0x407, 0, &t, "yyyy", small, 2));

    n = GetStringScripts(0, L"a\u0430 1\u0301", 5, out, 64);
    CHECK(60, n == 11 && same(out, L"Cyrl;Latn;", 22));
    CHECK(61, GetStringScripts(1, L"1\u0301", -1, out, 64) == 11 && same(out, L"Qaii;Zyyy;", 22));
    static const W rare[] = {0xd801, 0xdc00, 0x0378}; // Deseret, not assigned
    CHECK(62, GetStringScripts(0, rare, 3, out, 64) == 11 && same(out, L"Dsrt;Zzzz;", 22));
    CHECK(63, GetStringScripts(0, L"12", 2, out, 64) == 1 && !out[0] && GetStringScripts(0, L"a", 1, NULL, 0) == 6);
    CHECK(64, !GetStringScripts(0, L"a", 1, out, 5) && GetLastError() == 122);
    CHECK(65, VerifyScripts(0, L"Hani;Hira;Kana;", -1, L"Hira;", -1) && !VerifyScripts(0, L"Cyrl;", -1, L"Latn;", -1) && !GetLastError());
    CHECK(66, VerifyScripts(1, L"Cyrl;", -1, L"Latn;Cyrl;", 10) && !VerifyScripts(0, L"Cyrl", 4, L"Latn;", -1) && GetLastError() == 87);
    U units = 0;
    count = 0;
    CHECK(70, !FindPackagesByPackageFamily(L"No.Such_8wekyb3d8bbwe", 0x10, &count, NULL, &units, NULL, NULL) && !count && !units);
    CHECK(71, FindPackagesByPackageFamily(L"No.Such_8wekyb3d8bbwe", 0, &count, NULL, &units, NULL, NULL) == 87);
    CHECK(72, EnumCalendarInfoA(calendar, 0x409, 1, 2) && calendars == 1);
    CHECK(73, QueueUserAPC2(apc, (void *)(intptr_t)-2, 7, 0) && SleepEx(100, 1) == 0xc0 && apcs == 7);
    CHECK(74, !QueueUserAPC2(apc, (void *)(intptr_t)-2, 7, 1) && GetLastError() == 50);
    ExitProcess(0);
}
