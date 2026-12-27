// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetErrorMode(void);
API U SetErrorMode(U);
API U QueryDosDeviceW(const uint16_t *, uint16_t *, U);
API U QueryDosDeviceA(const char *, char *, U);
API U SetHandleCount(U);
API uint16_t *CharUpperW(uint16_t *);
API uint16_t *CharLowerW(uint16_t *);
API U GetLogicalDrives(void);
API U GetLogicalDriveStringsA(U, char *);
API U GetLogicalDriveStringsW(U, uint16_t *);
API U GetProcessHeap(void);
API U InterlockedIncrement(volatile U *);
API U InterlockedDecrement(volatile U *);
API U InterlockedExchange(volatile U *, U);
API U InterlockedCompareExchange(volatile U *, U, U);
API U HeapCreate(U, U, U);
API int HeapDestroy(U);
API void *HeapAlloc(U, U, U);
API int HeapFree(U, U, void *);
API void *HeapReAlloc(U, U, void *, U);
API U HeapSize(U, U, void *);
API int HeapSetInformation(U, U, const U *, U);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);

// A heap for code must really run what it holds, also after it moved.
static void check_code_heap(void) {
    static const unsigned char code[] = {0xb8, 42, 0, 0, 0, 0xc3}; // mov eax, 42; ret
    U heap = HeapCreate(0x40000, 0, 0);
    unsigned char *p = heap ? HeapAlloc(heap, 8, 64) : 0, *q;
    if (!heap) ExitProcess(57);
    if (!p) ExitProcess(GetLastError() + 1000);
    if (p[0] || p[63]) ExitProcess(58);
    if (((U)p & 7) || HeapSize(heap, 0, p) != 64) ExitProcess(50);
    for (U i = 0; i < sizeof code; ++i) p[i] = code[i];
    if (((int(__cdecl *)(void))p)() != 42) ExitProcess(51);
    p = HeapReAlloc(heap, 8, p, 100000);
    if (!p || p[99999] || ((int(__cdecl *)(void))p)() != 42) ExitProcess(52);
    if (!HeapFree(heap, 0, p) || HeapFree(heap, 0, p)) ExitProcess(53);
    // Freed neighbours merge and serve a larger request at the same place.
    p = HeapAlloc(heap, 0, 1000);
    q = HeapAlloc(heap, 0, 1000);
    if (!p || !q || p == q || !HeapFree(heap, 0, p) || !HeapFree(heap, 0, q)) ExitProcess(54);
    if (HeapAlloc(heap, 0, 1900) != p || !HeapDestroy(heap)) ExitProcess(55);
    if (HeapCreate(4, 0, 0) || GetLastError() != 50) ExitProcess(56);
}

static void check_operators(void) {
    U crt = LoadLibraryA("msvcrt.dll");
    for (U array = 0; array <= 1; ++array) {
        void *(__cdecl *allocate)(U) = GetProcAddress(crt, array ? "??_U@YAPAXI@Z" : "??2@YAPAXI@Z");
        void (__cdecl *release)(void *) = GetProcAddress(crt, array ? "??_V@YAXPAX@Z" : "??3@YAXPAX@Z");
        if (!crt || !allocate || !release) ExitProcess(41);
        unsigned char *p = allocate(65);
        if (!p) ExitProcess(42);
        p[64] = 17;
        release(p);
        release(0);
    }
}

void mainCRTStartup(void) {
    check_operators();
    check_code_heap();
    U heap = GetProcessHeap(), mode = 2;
    if (!heap || !HeapSetInformation(heap, 0, &mode, sizeof mode))
        ExitProcess(1);
    if (HeapSetInformation(heap, 0, &mode, 1) || GetLastError() != 87)
        ExitProcess(2);
    if (HeapSetInformation(UINT32_MAX, 0, &mode, sizeof mode) || GetLastError() != 6)
        ExitProcess(4);
    if (HeapSetInformation(heap, 9, 0, 0) || GetLastError() != 87)
        ExitProcess(5);
    U first = HeapCreate(0, 4096, 0), second = HeapCreate(1, 0, 4096);
    if (!first || !second || first == second || HeapDestroy(heap))
        ExitProcess(6);
    uint8_t *p = HeapAlloc(first, 8, 24);
    if (!p || p[0] || HeapSize(first, 0, p) != 24 || HeapSize(heap, 0, p) != UINT32_MAX)
        ExitProcess(7);
    p[0] = 77;
    if (HeapFree(second, 0, p))
        ExitProcess(81);
    if (HeapFree(heap, 0, p))
        ExitProcess(82);
    if (HeapReAlloc(second, 0, p, 16))
        ExitProcess(8);
    p = HeapReAlloc(first, 8, p, 8192);
    if (!p || p[0] != 77 || p[8191] || HeapSize(first, 0, p) != 8192)
        ExitProcess(9);
    if (!HeapFree(first, 0, p) || HeapFree(first, 0, p))
        ExitProcess(10);
    p = HeapAlloc(second, 0, 4096);
    if (!p || HeapAlloc(second, 0, 1) || HeapReAlloc(second, 0, p, 4097) ||
        HeapSize(second, 0, p) != 4096)
        ExitProcess(11);
    if (!HeapDestroy(second) || HeapFree(second, 0, p) || !HeapDestroy(first))
        ExitProcess(12);
    volatile U count = UINT32_MAX;
    U (__stdcall *add)(volatile U *, U) = GetProcAddress(LoadLibraryA("kernel32.dll"), "InterlockedExchangeAdd");
    if (!add || add(&count, 2) != UINT32_MAX || count != 1 ||
        add(&count, (U)-2) != 1 || count != UINT32_MAX) ExitProcess(40);
    if (InterlockedIncrement(&count) != 0 || count ||
        InterlockedDecrement(&count) != UINT32_MAX || count != UINT32_MAX ||
        InterlockedExchange(&count, 123) != UINT32_MAX || count != 123 ||
        InterlockedCompareExchange(&count, 456, 0) != 123 || count != 123 ||
        InterlockedCompareExchange(&count, 456, 123) != 123 || count != 456)
        ExitProcess(13);
    if (SetHandleCount(256) != 256)
        ExitProcess(14);
    char roots[105];
    uint16_t wide[105];
    wide[0] = 123;
    U n = GetLogicalDriveStringsW(0, 0), mask = GetLogicalDrives();
    if (!(mask & 4) || n < 5 || n > 105 || n % 4 != 1 ||
        GetLogicalDriveStringsW(n - 1, wide) != n || wide[0] != 123)
        ExitProcess(15);
    if (GetLogicalDriveStringsA(n, roots) != n - 1 || GetLogicalDriveStringsW(n, wide) != n - 1 ||
        roots[n - 1] || wide[n - 1])
        ExitProcess(16);
    for (U i = 0; i < n; ++i)
        if (roots[i] != wide[i])
            ExitProcess(17);
    for (U i = 0; i < n - 1; i += 4) {
        if (roots[i] < 'A' || roots[i] > 'Z' || roots[i + 1] != ':' ||
            roots[i + 2] != 0x5C || roots[i + 3])
            ExitProcess(18);
        mask ^= 1u << (roots[i] - 'A');
    }
    if (mask)
        ExitProcess(19);
    uint16_t word[] = {'z', 0x00fc, 0, 'k'};
    if (CharUpperW(word) != word || word[0] != 'Z' || word[1] != 0x00dc || word[3] != 'k' ||
        CharLowerW(word) != word || word[0] != 'z' || word[1] != 0x00fc ||
        (U)CharUpperW((uint16_t *)'c') != 'C' || (U)CharLowerW((uint16_t *)'X') != 'x')
        ExitProcess(20);
    U original = GetErrorMode();
    if (SetErrorMode(0x8001) != original || GetErrorMode() != 0x8001 ||
        SetErrorMode(2) != 0x8001 || SetErrorMode(original) != 2 || GetErrorMode() != original)
        ExitProcess(21);
    U chars = QueryDosDeviceW(0, wide, 105);
    if (chars != 4 || wide[0] != 'C' || wide[1] != ':' || wide[2] || wide[3])
        ExitProcess(22);
    if (QueryDosDeviceW(L"C:", wide, 1) || GetLastError() != 122 ||
        QueryDosDeviceW(L"C:\\", wide, 105) || GetLastError() != 2)
        ExitProcess(23);
    chars = QueryDosDeviceW(L"c:", wide, 105);
    if (chars != sizeof(L"\\Device\\HarddiskVolume1\0") / sizeof *wide)
        ExitProcess(24);
    for (U i = 0; i < chars; ++i)
        if (wide[i] != L"\\Device\\HarddiskVolume1\0"[i])
            ExitProcess(25);
    char narrow[64];
    if (QueryDosDeviceA("C:", narrow, 1) || GetLastError() != 122 || QueryDosDeviceA("C:\\", narrow, 64) ||
        GetLastError() != 2 || QueryDosDeviceA("a name longer than a drive", narrow, 64) || GetLastError() != 2)
        ExitProcess(60);
    if (QueryDosDeviceA("c:", narrow, 64) != chars)
        ExitProcess(61);
    for (U i = 0; i < chars; ++i)
        if (narrow[i] != (char)wide[i])
            ExitProcess(62);
    if (QueryDosDeviceA(0, narrow, 64) != 4 || narrow[0] != 'C' || narrow[1] != ':' || narrow[2] || narrow[3])
        ExitProcess(63);
    // Keep a small allocation alive after each temporary workspace.
    // Advancing the allocation hint monotonically strands large gaps
    // between these records and eventually blocks a larger workspace.
    uint8_t *records[82];
    for (U i = 0; i < 82; ++i) {
        uint8_t *workspace = HeapAlloc(heap, 0, 16u << 20);
        records[i] = HeapAlloc(heap, 0, 4096);
        if (!workspace || !records[i] || !HeapFree(heap, 0, workspace))
            ExitProcess(26);
        records[i][0] = (uint8_t)i;
    }
    void *next = HeapAlloc(heap, 0, 64u << 20);
    if (!next || !HeapFree(heap, 0, next))
        ExitProcess(27);
    for (U i = 0; i < 82; ++i)
        if (records[i][0] != i || !HeapFree(heap, 0, records[i]))
            ExitProcess(28);
    // From here on a wrong release would end the process.
    if (!HeapSetInformation(0, 1, 0, 0) || HeapSetInformation(0, 1, &mode, 4) || GetLastError() != 87)
        ExitProcess(3);
    ExitProcess(0);
}
