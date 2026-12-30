// SPDX-License-Identifier: MIT
// SHRegGetUSValue: private user value, ignored user hive, and seeded machine value.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
#define USER ((H)(int)0x80000001)
#define CHECK(expr) do { if (!(expr)) return __LINE__; } while (0)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API long __stdcall RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API long __stdcall RegSetValueExW(H, const W *, U, U, const void *, U);
API long __stdcall RegCloseKey(H);
API long __stdcall RegDeleteKeyW(H, const W *);
API long __stdcall SHRegGetUSValueA(const char *, const char *, U *, void *, U *, int, void *, U);
API long __stdcall SHRegGetUSValueW(const W *, const W *, U *, void *, U *, int, void *, U);

#ifdef _WIN64
#define KEY "Software\\WXERegUser64"
#else
#define KEY "Software\\WXERegUser32"
#endif
#define MACHINE_PATH "SOFTWARE\\Microsoft\\Windows\\CurrentVersion"
#define WIDE(s) L##s
#define WIDEN(s) WIDE(s)

static U check(H key, int wide) {
    U value = 0x12345678, fallback = 0x87654321, type, bytes;
    U data[2] = {0, 0xfeedface};
#define GET(ignore, def, n) (wide ? \
    SHRegGetUSValueW(WIDEN(KEY), L"Probe", &type, data, &bytes, ignore, def, n) : \
    SHRegGetUSValueA(KEY, "Probe", &type, data, &bytes, ignore, def, n))
    bytes = sizeof data;
    CHECK((wide ? SHRegGetUSValueW(WIDEN(KEY), L"Absent", &type, data, &bytes, 0, 0, 0)
                : SHRegGetUSValueA(KEY, "Absent", &type, data, &bytes, 0, 0, 0)) == 2);
    CHECK(!RegSetValueExW(key, L"Probe", 0, 4, &value, sizeof value));
    bytes = sizeof data;
    CHECK(!GET(0, &fallback, 4));
    CHECK(type == 4 && bytes == 4 && data[0] == value && data[1] == 0xfeedface);
    bytes = 2;
    data[0] = 0;
    CHECK(GET(0, 0, 0) == 234 && bytes == 4 && !(data[0] >> 16));
    // The existing DWORD does not fit, but the shorter default does.
    bytes = 2;
    type = 3;
    data[0] = 0xabcdef01;
    CHECK(!GET(0, &fallback, 2));
    CHECK(type == 3 && bytes == 2 && data[0] == 0xabcd4321 && data[1] == 0xfeedface);
    bytes = sizeof data;
    CHECK(GET(1, 0, 0) == 2);
    bytes = sizeof data;
    type = 3;
    CHECK(!GET(1, &fallback, 4));
    CHECK(type == 3);
    CHECK(bytes == 4 && data[0] == fallback && data[1] == 0xfeedface);
    bytes = 2;
    data[0] = 0;
    CHECK(GET(1, &fallback, 4) == 234 && bytes == 4 && !data[0] && type == 3);
    bytes = 0;
    CHECK(!(wide ? SHRegGetUSValueW(WIDEN(KEY), L"Probe", &type, 0, &bytes, 0, 0, 0)
                 : SHRegGetUSValueA(KEY, "Probe", &type, 0, &bytes, 0, 0, 0)));
    CHECK(bytes == 4 && type == 4);
#undef GET
    // Both machine views provide this value. Never change the machine hive.
    W path[32];
    static const char expected[] = "C:\\Program Files";
    for (int ignore = 0; ignore <= 1; ++ignore) {
        bytes = sizeof path;
        type = 0;
        long rc = wide
            ? SHRegGetUSValueW(WIDEN(MACHINE_PATH), L"ProgramW6432Dir", &type, path, &bytes, ignore, 0, 0)
            : SHRegGetUSValueA(MACHINE_PATH, "ProgramW6432Dir", &type, path, &bytes, ignore, 0, 0);
        CHECK(!rc && type == 1 && bytes == sizeof expected * (wide ? 2 : 1));
        for (U i = 0; i < sizeof expected; ++i)
            CHECK((wide ? path[i] : ((char *)path)[i]) == expected[i]);
    }
    return 0;
}

void start(void) {
    H key;
    U disposition = 0;
    if (RegCreateKeyExW(USER, WIDEN(KEY), 0, 0, 0, 3, 0, &key, &disposition)) ExitProcess(1);
    if (disposition != 1) {
        RegCloseKey(key);
        ExitProcess(2);
    }
    U status = check(key, 1);
    if (!status && (status = check(key, 0))) status += 100;
    long closed = RegCloseKey(key);
    long deleted = RegDeleteKeyW(USER, WIDEN(KEY));
    ExitProcess(status ? status : (closed || deleted ? 3 : 0));
}
