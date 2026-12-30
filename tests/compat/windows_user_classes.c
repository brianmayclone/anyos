// SPDX-License-Identifier: MIT
// Per-user COM registration is redirected below CLSID. Its sibling is shared.
// Use separate names for the two executables so a failed run cannot mask the next.
#include <stdint.h>
typedef uintptr_t Key;
typedef unsigned U;
typedef uint16_t W;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API long __stdcall RegOpenKeyExW(Key, const W *, U, U, Key *);
API long __stdcall RegCreateKeyExW(Key, const W *, U, W *, U, U, void *, Key *, U *);
API long __stdcall RegSetValueExW(Key, const W *, U, U, const void *, U);
API long __stdcall RegQueryValueExW(Key, const W *, U *, U *, void *, U *);
API long __stdcall RegDeleteValueW(Key, const W *);
API long __stdcall RegDeleteKeyExW(Key, const W *, U, U);
API long __stdcall RegCloseKey(Key);

#define USER ((Key)(intptr_t)(int32_t)0x80000001u)
#define MERGED ((Key)(intptr_t)(int32_t)0x80000000u)
#define CLASSES L"Software\\Classes"
#ifdef _M_IX86
#define ID L"{79991E42-25BC-40E2-8DC9-E6DFB89BD732}"
#else
#define ID L"{79991E42-25BC-40E2-8DC9-E6DFB89BD764}"
#endif
#define CLASS L"CLSID\\" ID
#define RELATIVE ID L"\\InprocServer32"
#define SERVER L"CLSID\\" RELATIVE
#define NEIGHBOUR L"CLSIDNeighbour." ID
#define UNDER(path) CLASSES L"\\" path
enum { WOW32 = 0x200, WOW64 = 0x100, READ = 0x20019, ALL = 0xf003f, STRING = 1, MISSING = 2 };
static const W dll32[] = L"probe32.dll", dll64[] = L"probe64.dll";

static int absent(const W *path, U view) {
    Key key;
    long err = RegOpenKeyExW(USER, path, 0, READ | view, &key);
    if (!err) RegCloseKey(key);
    return err == MISSING;
}

static int put(const W *path, U view, const W *value) {
    Key key;
    if (RegCreateKeyExW(USER, path, 0, 0, 0, ALL | view, 0, &key, 0)) return 0;
    long err = RegSetValueExW(key, 0, 0, STRING, value, sizeof dll32);
    return !RegCloseKey(key) && !err;
}

static int matches(Key root, const W *path, U view, const W *expected) {
    Key key;
    if (RegOpenKeyExW(root, path, 0, READ | view, &key)) return 0;
    W data[sizeof dll32 / sizeof(W)];
    U bytes = sizeof data, type = 0;
    long err = RegQueryValueExW(key, 0, 0, &type, data, &bytes);
    if (RegCloseKey(key) || err || type != STRING || bytes != sizeof data) return 0;
    for (U i = 0; i < sizeof data / sizeof(W); ++i)
        if (data[i] != expected[i]) return 0;
    return 1;
}

static U check_view(U view, const W *expected) {
    if (!matches(USER, UNDER(SERVER), view, expected)) return 1;
    if (!matches(MERGED, SERVER, view, expected)) return 2;
    Key parent;
    if (RegOpenKeyExW(USER, CLASSES, 0, READ | view, &parent)) return 3;
    int inherited = matches(parent, SERVER, 0, expected);
    int explicit_view = matches(parent, SERVER, view, expected);
    if (RegCloseKey(parent)) return 4;
    if (!inherited) return 5;
    if (!explicit_view) return 6;
    if (!matches(USER, UNDER(NEIGHBOUR), view, dll64)) return 7;
    return 0;
}

// An explicit child view overrides the open CLSID handle for this lookup only.
static U switch_view(Key root, const W *path, U view) {
    Key parent;
    if (RegOpenKeyExW(root, path, 0, READ | view, &parent)) return 1;
    U other = view == WOW32 ? WOW64 : WOW32;
    const W *original = view == WOW32 ? dll32 : dll64;
    const W *switched = other == WOW32 ? dll32 : dll64;
    U err = 0;
    if (!matches(parent, RELATIVE, 0, original)) err = 2;
    else if (!matches(parent, RELATIVE, other, switched)) err = 3;
    else if (!matches(parent, RELATIVE, 0, original)) err = 4;
    if (RegCloseKey(parent) && !err) err = 5;
    return err;
}

static int erase(const W *path, U view) {
    Key key;
    long err = RegOpenKeyExW(USER, path, 0, ALL | view, &key);
    if (err) return err == MISSING;
    err = RegDeleteValueW(key, 0);
    long closed = RegCloseKey(key);
    long deleted = RegDeleteKeyExW(USER, path, view, 0);
    return (!err || err == MISSING) && !closed && !deleted && absent(path, view);
}

static U exercise(void) {
    if (!put(UNDER(SERVER), WOW32, dll32)) return 2;
    // A failed alternate-view lookup must not retry the physical node
    // of the parent through the merged classes fallback.
    Key parent, child;
    if (RegOpenKeyExW(MERGED, L"CLSID", 0, READ | WOW32, &parent)) return 91;
    long err64 = RegOpenKeyExW(parent, RELATIVE, 0, READ | WOW64, &child);
    if (!err64) RegCloseKey(child);
    if (RegCloseKey(parent) || err64 != MISSING) return 92;
    if (!put(UNDER(SERVER), WOW64, dll64)) return 3;
    if (!put(UNDER(NEIGHBOUR), WOW32, dll32)) return 4;
    if (!matches(USER, UNDER(NEIGHBOUR), WOW64, dll32)) return 5;
    if (!put(UNDER(NEIGHBOUR), WOW64, dll64)) return 6;
    U err = check_view(WOW32, dll32);
    if (err) return 10 + err;
    err = check_view(WOW64, dll64);
    if (err) return 20 + err;
    err = check_view(0, sizeof(Key) == 4 ? dll32 : dll64);
    if (err) return 30 + err;
    err = switch_view(USER, UNDER(L"CLSID"), WOW32);
    if (err) return 50 + err;
    err = switch_view(USER, UNDER(L"CLSID"), WOW64);
    if (err) return 60 + err;
    err = switch_view(MERGED, L"CLSID", WOW32);
    if (err) return 70 + err;
    err = switch_view(MERGED, L"CLSID", WOW64);
    return err ? 80 + err : 0;
}

void mainCRTStartup(void) {
    // Refuse to modify any existing registration, even in a disposable guest.
    for (U view = WOW64; view <= WOW32; view += WOW64)
        if (!absent(UNDER(CLASS), view) || !absent(UNDER(NEIGHBOUR), view)) ExitProcess(1);
    U err = exercise();
    for (U view = WOW32; view >= WOW64; view -= WOW64) {
        if (!erase(UNDER(SERVER), view) && !err) err = 41;
        if (!absent(UNDER(CLASS), view) && RegDeleteKeyExW(USER, UNDER(CLASS), view, 0) && !err) err = 42;
        if (!absent(UNDER(CLASS), view) && !err) err = 43;
        if (!erase(UNDER(NEIGHBOUR), view) && !err) err = 44;
        if (view == WOW32 && !err && !matches(USER, UNDER(SERVER), WOW64, dll64)) err = 45;
    }
    ExitProcess(err);
}
