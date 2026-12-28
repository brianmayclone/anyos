// SPDX-License-Identifier: MIT
// Compare locale-name formatting with LCID controls even when one export is absent.
#include <stdint.h>
typedef unsigned short W;
typedef uintptr_t Handle;
#define K __declspec(dllimport) __stdcall
Handle K LoadLibraryW(const W *);
Handle K GetProcAddress(Handle, const char *);
unsigned K GetLastError(void);
void K SetLastError(unsigned);
void K ExitProcess(unsigned);
typedef int (__stdcall *ById)(unsigned, unsigned, const W *, const W *, W *, int);
typedef int (__stdcall *DateEx)(const W *, unsigned, const W *, const W *, W *, int, const W *);
typedef int (__stdcall *TimeEx)(const W *, unsigned, const W *, const W *, W *, int);

static const W stamp[] = {2024, 2, 4, 29, 17, 6, 9, 0};

static int check(Handle kernel, unsigned i) {
    static const char *names[] = {"GetDateFormatEx", "GetTimeFormatEx", "GetDateFormatW", "GetTimeFormatW"};
    const W *pattern = i & 1 ? L"HH:mm:ss" : L"yyyy-MM-dd";
    const W *expected = i & 1 ? L"17:06:09" : L"2024-02-29";
    int size = i & 1 ? 9 : 11;
    SetLastError(701);
    Handle fn = GetProcAddress(kernel, names[i]);
    if (!fn) return GetLastError() == 127 ? 1 : 2;
    W text[12];
    for (int j = 0; j < 12; ++j) text[j] = 0xaaaa;
    for (int cap = 0; cap <= size; cap += size) {
        W *out = cap ? text : 0;
        int n;
        if (i == 0) n = ((DateEx)fn)(L"en-US", 0, stamp, pattern, out, cap, 0);
        else if (i == 1) n = ((TimeEx)fn)(L"en-US", 0, stamp, pattern, out, cap);
        else n = ((ById)fn)(0x409, 0, stamp, pattern, out, cap);
        if (n != size) return 2;
    }
    for (int j = 0; j < size; ++j)
        if (text[j] != expected[j]) return 2;
    return text[size] != 0xaaaa ? 2 : 0;
}

void mainCRTStartup(void) {
    Handle kernel = LoadLibraryW(L"kernel32.dll");
    if (!kernel) ExitProcess(255);
    unsigned result = 0;
    for (unsigned i = 0; i < 4; ++i) {
        int status = check(kernel, i);
        if (status) result |= 1u << (i + (status == 1 ? 0 : 4));
    }
    ExitProcess(result);
}
