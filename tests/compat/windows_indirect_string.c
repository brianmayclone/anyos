// SPDX-License-Identifier: MIT
// SHLoadIndirectString and RegLoadMUIStringW with texts that name a string
// resource, here one of this program. The exit code is the line of the failed
// check. PE32 and PE32+.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API U __stdcall GetModuleFileNameW(H, W *, U);
API int __stdcall lstrcmpW(const W *, const W *);
API int __stdcall SHLoadIndirectString(const W *, W *, U, void **);
API long __stdcall RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API long __stdcall RegSetValueExW(H, const W *, U, U, const void *, U);
API long __stdcall RegDeleteKeyW(H, const W *);
API long __stdcall RegCloseKey(H);
API long __stdcall RegLoadMUIStringW(H, const W *, W *, U, U *, U, const W *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define USER ((H)(intptr_t)(int)0x80000001)
static W source[400], folder[300], out[100];
static U join(W *to, U n, const W *text) {
    for (; *text; ++text) to[n++] = *text;
    to[n] = 0;
    return n;
}

void __stdcall start(void) {
    CHECK(!SHLoadIndirectString(L"plain", out, 100, NULL) && !lstrcmpW(out, L"plain"));
    U n = GetModuleFileNameW(0, folder, 300), name = n;
    source[0] = '@';
    U end = join(source, 1, folder);
    join(source, end, L",-7");
    CHECK(!SHLoadIndirectString(source, out, 100, NULL) && !lstrcmpW(out, L"Stra\u00dfe"));
    CHECK(SHLoadIndirectString(source, out, 3, NULL) < 0);
    join(source, end, L",-7;v2");
    CHECK(!SHLoadIndirectString(source, out, 100, NULL) && !lstrcmpW(out, L"Stra\u00dfe"));
    join(source, end, L",-8");
    CHECK(SHLoadIndirectString(source, out, 100, NULL) < 0);
    CHECK(SHLoadIndirectString(L"@wxe-none.dll,-7", out, 100, NULL) < 0);

    // In the registry the file may be given without its folder.
    H key;
    CHECK(!RegCreateKeyExW(USER, L"Software\\WxeIndirect", 0, NULL, 0, 0x2001f, NULL, &key, NULL));
    while (folder[name - 1] != '\\') --name;
    end = join(source, 1, folder + name);
    end = join(source, end, L",-7");
    folder[name] = 0;
    CHECK(!RegSetValueExW(key, L"Text", 0, 1, source, (end + 1) * 2));
    U size = 0;
    CHECK(!RegLoadMUIStringW(key, L"Text", out, sizeof out, &size, 0, folder));
    CHECK(!lstrcmpW(out, L"Stra\u00dfe") && size == 14);
    CHECK(RegLoadMUIStringW(key, L"Text", out, 4, &size, 0, folder) == 234 && size == 14);
    CHECK(RegLoadMUIStringW(key, L"Text", out, sizeof out, &size, 1, folder) == 87);
    RegCloseKey(key);
    CHECK(!RegDeleteKeyW(USER, L"Software\\WxeIndirect"));
    ExitProcess(0);
}
