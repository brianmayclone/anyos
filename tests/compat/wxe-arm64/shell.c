// SPDX-License-Identifier: MIT
// Known folder ownership, native System32 and independent path copies.
typedef unsigned short WCHAR;
typedef unsigned char GUID[16];
#define IMPORT __declspec(dllimport)
IMPORT unsigned SHGetKnownFolderPath(const GUID, unsigned, void *, WCHAR **);
IMPORT unsigned SHGetFolderPathW(void *, unsigned, void *, unsigned, WCHAR *);
IMPORT unsigned SHGetFolderPathA(void *, unsigned, void *, unsigned, char *);
IMPORT WCHAR **CommandLineToArgvW(const WCHAR *, int *);
IMPORT void *LocalFree(void *);
IMPORT void CoTaskMemFree(void *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);

static int same(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b) { a++; b++; }
    return *a == *b;
}

void mainCRTStartup(void) {
    static const GUID system = {0x77,0x4e,0xc1,0x1a,0xe7,0x02,0x5d,0x4e,
                                0xb7,0x44,0x2e,0xb1,0xae,0x51,0x98,0xb7};
    static const GUID unknown = {0};
    WCHAR *first = 0, *second = 0, legacy[260];
    if (SHGetKnownFolderPath(system, 0, 0, &first) || !first ||
        !same(first, L"C:\\Windows\\System32")) ExitProcess(61);
    if (SHGetKnownFolderPath(system, 0x4000, 0, &second) || !second ||
        first == second || !same(first, second)) ExitProcess(62);
    first[0] = 'D';
    CoTaskMemFree(first);
    if (SHGetFolderPathW(0, 37, 0, 0, legacy) || !same(legacy, second)) ExitProcess(63);
    char ansi[260];
    if (SHGetFolderPathA(0, 37, 0, 0, ansi)) ExitProcess(67);
    for (unsigned i = 0; i < 260; ++i) {
        if (ansi[i] != second[i]) ExitProcess(68);
        if (!ansi[i]) break;
    }
    CoTaskMemFree(second);
    WCHAR *result = legacy;
    if (SHGetKnownFolderPath(unknown, 0, 0, &result) != 0x80070002 || result)
        ExitProcess(64);
    int argc = 0;
    WCHAR **argv = CommandLineToArgvW(L"tool \"two words\" end", &argc);
    if (!argv || argc != 3 || !same(argv[1], L"two words") || !same(argv[2], L"end"))
        ExitProcess(65);
    if (LocalFree(argv)) ExitProcess(66);
    ExitProcess(42);
}
