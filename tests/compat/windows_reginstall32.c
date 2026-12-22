// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef unsigned H;
typedef uint16_t W;
typedef struct { const char *name, *value; } Entry;
typedef struct { unsigned count; const Entry *entries; } Table;
typedef long (__stdcall *Install)(H, const char *, const Table *);

#define API __declspec(dllimport) __stdcall
API void ExitProcess(unsigned);
API H LoadLibraryA(const char *);
API int FreeLibrary(H);
API Install GetProcAddress(H, const char *);
API H GetModuleHandleW(const W *);
API unsigned GetModuleFileNameW(H, W *, unsigned);
API long RegOpenKeyExW(H, const W *, unsigned, unsigned, H *);
API long RegQueryValueExW(H, const W *, unsigned *, unsigned *, void *, unsigned *);
API long RegCloseKey(H);

#define USER 0x80000001u
#define PATH L"Software\\WXERegInstall32"

static int string_value(H key, const W *name, unsigned type, const W *expected) {
    W value[260];
    unsigned kind = 0, bytes = sizeof value;
    if (RegQueryValueExW(key, name, 0, &kind, value, &bytes) || type != kind ||
        bytes > sizeof value || (bytes & 1)) return 0;
    for (unsigned i = 0; i < bytes / 2; ++i) {
        if (value[i] != expected[i]) return 0;
        if (!expected[i]) return (i + 1) * 2 == bytes;
    }
    return 0;
}

void mainCRTStartup(void) {
    H module = GetModuleHandleW(0), key;
    W path[260];
    unsigned n = GetModuleFileNameW(module, path, 260);
    if (!module || !n || n >= 260) ExitProcess(10);
    H dll = LoadLibraryA("ADVPACK.DLL");
    if (!dll) ExitProcess(11);
    Install add = GetProcAddress(dll, "RegInstall");
    Install remove = GetProcAddress(dll, "RegInstallA");
    if (!add || !remove) ExitProcess(12);
    if (RegOpenKeyExW(USER, PATH, 0, 1, &key) != 2) ExitProcess(13);
    if (add(module, "Absent", 0) >= 0) ExitProcess(14);

    static const Entry entries[] = {{"TOKEN", "from caller"}};
    static const Table table = {1, entries};
    if (add(module, "Reg", &table) < 0) ExitProcess(15);
    if (RegOpenKeyExW(USER, PATH, 0, 1, &key)) ExitProcess(16);
    if (!string_value(key, 0, 1, L"Registry, probe")) ExitProcess(17);
    if (!string_value(key, L"Path", 2, path)) ExitProcess(18);
    unsigned type = 0, number = 0, bytes = sizeof number;
    if (RegQueryValueExW(key, L"Number", 0, &type, &number, &bytes) ||
        type != 4 || bytes != 4 || number != 42 || RegCloseKey(key)) ExitProcess(19);
    if (RegOpenKeyExW(USER, PATH L"\\Child", 0, 1, &key) ||
        !string_value(key, L"FromCaller", 1, L"from caller") || RegCloseKey(key))
        ExitProcess(20);
    if (remove(module, "Unreg", 0) < 0) ExitProcess(21);
    if (RegOpenKeyExW(USER, PATH, 0, 1, &key) != 2 ||
        RegOpenKeyExW(USER, PATH L"\\Child", 0, 1, &key) != 2) ExitProcess(22);
    if (!FreeLibrary(dll)) ExitProcess(23);
    ExitProcess(0);
}
