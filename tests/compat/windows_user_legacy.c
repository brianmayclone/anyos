// SPDX-License-Identifier: MIT
// Stage both registrations in the formerly shared per-user branch. Run the
// read-only verifier after changing only WXE in the same disposable guest.
#include <stdint.h>

#ifdef TEST_DLL
int __stdcall DllMain(uintptr_t module, unsigned reason, void *reserved) {
    (void)module;
    (void)reason;
    (void)reserved;
    return 1;
}
__declspec(dllexport) unsigned test_width(void) { return 8 * sizeof(void *); }
#else
typedef uintptr_t Key;
typedef unsigned U;
typedef uint16_t W;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API long __stdcall RegOpenKeyExW(Key, const W *, U, U, Key *);
API long __stdcall RegQueryValueExW(Key, const W *, U *, U *, void *, U *);
API long __stdcall RegCloseKey(Key);
#define USER ((Key)0x80000001u)
#define MERGED ((Key)0x80000000u)
#define USER_PATH(name) L"Software\\Classes\\" name
#define GUID32 L"CLSID\\{921B4D7B-8EB7-4A46-B4A0-9406D36A8632}"
#define GUID64 L"CLSID\\{921B4D7B-8EB7-4A46-B4A0-9406D36A8664}"
#define SERVER32 GUID32 L"\\InprocServer32"
#define SERVER64 GUID64 L"\\InprocServer32"
static const W dll32[] = L"C:\\wxetest32.dll";
#ifndef VERIFY
static const W dll64[] = L"C:\\wxetest64.dll";
_Static_assert(sizeof dll32 == sizeof dll64, "server path size");
#endif
static const W model[] = L"Both";
enum { READ = 0x20019, STRING = 1, MISSING = 2 };

static int matches(Key key, const W *name, const W *expected, U bytes) {
    W value[32];
    U size = sizeof value, type = 0;
    if (RegQueryValueExW(key, name, 0, &type, value, &size) || type != STRING || size != bytes)
        return 0;
    for (U i = 0; i < bytes / sizeof(W); ++i)
        if (value[i] != expected[i]) return 0;
    return 1;
}

static U visible(Key root, const W *path, const W *dll) {
    Key key;
    if (RegOpenKeyExW(root, path, 0, READ, &key)) return 1;
    U err = 0;
    if (!matches(key, 0, dll, sizeof dll32)) err = 2;
    else if (!matches(key, L"ThreadingModel", model, sizeof model)) err = 3;
    if (RegCloseKey(key) && !err) err = 4;
    return err;
}

static int absent(Key root, const W *path) {
    Key key;
    long err = RegOpenKeyExW(root, path, 0, READ, &key);
    if (!err) RegCloseKey(key);
    return err == MISSING;
}

#ifndef VERIFY
API long __stdcall RegCreateKeyExW(Key, const W *, U, W *, U, U, void *, Key *, U *);
API long __stdcall RegSetValueExW(Key, const W *, U, U, const void *, U);
static U install(const W *path, const W *dll) {
    Key key;
    U created = 0;
    if (RegCreateKeyExW(USER, path, 0, 0, 0, 0x20006, 0, &key, &created)) return 1;
    U err = 0;
    if (created != 1) err = 2;
    else if (RegSetValueExW(key, 0, 0, STRING, dll, sizeof dll32)) err = 3;
    else if (RegSetValueExW(key, L"ThreadingModel", 0, STRING, model, sizeof model)) err = 4;
    if (RegCloseKey(key) && !err) err = 5;
    return err;
}
#endif

void mainCRTStartup(void) {
    U err;
#ifndef VERIFY
    if (!absent(USER, USER_PATH(GUID32)) || !absent(USER, USER_PATH(GUID64)) ||
        !absent(MERGED, GUID32) || !absent(MERGED, GUID64)) ExitProcess(1);
    if ((err = install(USER_PATH(SERVER32), dll32))) ExitProcess(10 + err);
    if ((err = install(USER_PATH(SERVER64), dll64))) ExitProcess(20 + err);
#endif
    if ((err = visible(USER, USER_PATH(SERVER32), dll32))) ExitProcess(30 + err);
    if ((err = visible(MERGED, SERVER32, dll32))) ExitProcess(40 + err);
#ifdef VERIFY
    if (!absent(USER, USER_PATH(SERVER64))) ExitProcess(51);
    if (!absent(MERGED, SERVER64)) ExitProcess(61);
#else
    if ((err = visible(USER, USER_PATH(SERVER64), dll64))) ExitProcess(50 + err);
    if ((err = visible(MERGED, SERVER64, dll64))) ExitProcess(60 + err);
#endif
    ExitProcess(0);
}
#endif
