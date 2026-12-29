// SPDX-License-Identifier: MIT
// The key with the program folders in both views: programs can count and list
// it, and its values name the folders of the view. Exits with 0.
typedef unsigned short W;
typedef unsigned U;
typedef void *H;
#define API __declspec(dllimport)
#ifdef _WIN64
#define CALL
#else
#define CALL __stdcall
#endif
API long CALL RegOpenKeyExW(H, const W *, U, U, H *);
API long CALL RegQueryInfoKeyW(H, W *, U *, U *, U *, U *, U *, U *, U *, U *, U *, void *);
API long CALL RegEnumValueW(H, U, W *, U *, U *, U *, void *, U *);
API long CALL RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long CALL RegCloseKey(H);
API void CALL ExitProcess(U);

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}

static U view(U access) {
    const W *native = L"C:\\Program Files", *x86 = L"C:\\Program Files (x86)";
    const W *common = L"C:\\Program Files\\Common Files";
    const W *common_x86 = L"C:\\Program Files (x86)\\Common Files";
    const W *expected[] = {access == 0x100 ? native : x86, access == 0x100 ? common : common_x86,
                           x86, common_x86, native, common};
    static const W *const names[] = {L"ProgramFilesDir", L"CommonFilesDir", L"ProgramFilesDir (x86)",
                                     L"CommonFilesDir (x86)", L"ProgramW6432Dir", L"CommonW6432Dir"};
    H key;
    U keys = 0, values = 0, found = 0, i;
    static W name[260], text[260];
    if (RegOpenKeyExW((H)(long long)(int)0x80000002, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion", 0,
                      0x20019 | access, &key)) return 1;
    if (RegQueryInfoKeyW(key, 0, 0, 0, &keys, 0, 0, &values, 0, 0, 0, 0) || values < 6) return 2;
    for (i = 0; i < values; ++i) {
        U n = 260;
        for (U j = 0; j < 260; ++j) name[j] = 0xffff;
        if (RegEnumValueW(key, i, name, &n, 0, 0, 0, 0)) return 3;
        if (n >= 260 || name[n]) return 3;
        for (U k = 0; k < 6; ++k)
            if (same(name, names[k])) {
                if (found & (1u << k)) return 4;
                found |= 1u << k;
            }
    }
    if (found != 0x3f) return 4;
    U n = 260;
    if (RegEnumValueW(key, values, name, &n, 0, 0, 0, 0) != 259) return 5;
    for (U k = 0; k < 6; ++k) {
        U size = sizeof text, type = 0, length = 0;
        while (expected[k][length]) ++length;
        for (U j = 0; j <= length; ++j) text[j] = 0xffff;
        if (RegQueryValueExW(key, names[k], 0, &type, text, &size)) return 6;
        if (type != 1 || size != (length + 1) * sizeof(W)) return 7;
        if (text[length] || !same(text, expected[k])) return 8;
    }
    if (RegCloseKey(key)) return 9;
    return 0;
}

void mainCRTStartup(void) {
    U a = view(0x100), b = view(0x200);
    ExitProcess(a ? 10 + a : b ? 20 + b : 0);
}
