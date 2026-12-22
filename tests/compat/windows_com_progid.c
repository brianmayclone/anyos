// SPDX-License-Identifier: MIT
// PE32 COM reverse lookup. Use a disposable guest. Only the test's own
// freshly created user registration may be changed or removed.
#include <stdint.h>
#include <stddef.h>

typedef uintptr_t Key;
typedef uint16_t W;
typedef unsigned U;
#define IMPORT __declspec(dllimport)
IMPORT U __stdcall CLSIDFromProgID(const W *, void *);
IMPORT U __stdcall ProgIDFromCLSID(const void *, W **);
IMPORT void __stdcall CoTaskMemFree(void *);
IMPORT long __stdcall RegCreateKeyExW(Key, const W *, U, W *, U, U, void *, Key *, U *);
IMPORT long __stdcall RegSetValueExW(Key, const W *, U, U, const void *, U);
IMPORT long __stdcall RegDeleteKeyW(Key, const W *);
IMPORT long __stdcall RegCloseKey(Key);
IMPORT __declspec(noreturn) void __stdcall ExitProcess(U);

static const Key user = 0x80000001u;
static const W key[] = L"Software\\Classes\\CLSID\\{5212DFA2-C2F2-40F9-BD35-729A9AF59B43}";
static const uint8_t id[16] = {
    0xa2,0xdf,0x12,0x52,0xf2,0xc2,0xf9,0x40,0xbd,0x35,0x72,0x9a,0x9a,0xf5,0x9b,0x43
};
static const W name[] = L"WXE.LookupTest.17";

static int equal(const W *a, const W *b) {
    if (!a || !b) return 0;
    while (*a && *a == *b) { ++a; ++b; }
    return *a == *b;
}

static U registered(Key k) {
    if (RegSetValueExW(k, NULL, 0, 1, name, sizeof name)) return 10;
    W *a = NULL, *b = NULL;
    if (ProgIDFromCLSID(id, &a) || !equal(a, name)) return 11;
    if (ProgIDFromCLSID(id, &b) || !equal(b, name) || b == a) return 12;
    a[0] = 'Z';
    CoTaskMemFree(a);
    if (!equal(b, name)) return 13;
    CoTaskMemFree(b);
    static const W bad[] = L"Bad\\Path";
    if (RegSetValueExW(k, NULL, 0, 1, bad, sizeof bad)) return 14;
    b = (W *)1;
    if (ProgIDFromCLSID(id, &b) != 0x80040150u || b) return 15;
    return 0;
}

static U check(void) {
    W *out = (W *)1;
    if (ProgIDFromCLSID(id, &out) != 0x80040154u || out) return 1;
    if (!ProgIDFromCLSID(NULL, &out) || out || !ProgIDFromCLSID(id, NULL)) return 2;
    uint8_t xml[16];
    if (CLSIDFromProgID(L"MSXML2.domDOCUMENT.6.0", xml)) return 3;
    if (ProgIDFromCLSID(xml, &out) || !equal(out, L"Msxml2.DOMDocument.6.0")) return 4;
    CoTaskMemFree(out);

    Key parent = 0, child = 0;
    U disposition = 0;
    if (RegCreateKeyExW(user, key, 0, NULL, 0, 0x2001f, NULL, &parent, &disposition))
        return 5;
    if (disposition != 1) {
        RegCloseKey(parent);
        return 6;
    }
    U status = 7;
    if (!RegCreateKeyExW(parent, L"ProgID", 0, NULL, 0, 0x2001f, NULL, &child, &disposition)) {
        if (disposition == 1) status = registered(child);
        RegCloseKey(child);
        if (disposition == 1 && RegDeleteKeyW(parent, L"ProgID") && !status) status = 20;
    }
    RegCloseKey(parent);
    if (RegDeleteKeyW(user, key) && !status) status = 21;
    out = (W *)1;
    if (!status && (ProgIDFromCLSID(id, &out) != 0x80040154u || out)) status = 22;
    return status;
}
void mainCRTStartup(void) { ExitProcess(check()); }
