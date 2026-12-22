// SPDX-License-Identifier: MIT
// RPCRT4 UUID conversion. The output GUID uses Windows' little-endian
// ordering for Data1..Data3, followed by the eight original Data4 bytes.
#include <stdint.h>
#include <stddef.h>

#ifdef _WIN32
#define IMPORT __declspec(dllimport)
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT unsigned UuidToStringW(const void *, uint16_t **);
IMPORT unsigned RpcStringFreeW(uint16_t **);
#else
#define IMPORT
#endif
IMPORT unsigned UuidFromStringA(const char *, void *);
IMPORT unsigned UuidFromStringW(const uint16_t *, void *);

static int equal(const uint8_t *a, const uint8_t *b) {
    for (unsigned i = 0; i < 16; ++i)
        if (a[i] != b[i]) return 0;
    return 1;
}

static unsigned check(void) {
    static const char text[] = "00112233-4455-6677-8899-aAbBcCdDeEfF";
    static const uint16_t wide[] = L"00112233-4455-6677-8899-aabbccddeeff";
    static const uint8_t expected[] = {
        0x33, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66,
        0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff
    };
    static const uint8_t nil[16];
    static const char *const invalid[] = {
        "", "0", "00112233-4455-6677-8899-aabbccddeef",
        "00112233-4455-6677-8899-aabbccddeeff0",
        "00112233-4455-6677-8899-aabbccddeefg",
        "00112233:4455-6677-8899-aabbccddeeff",
        "{00112233-4455-6677-8899-aabbccddeeff}"
    };
    uint8_t a[16], b[16];
    if (UuidFromStringA(text, a) || !equal(a, expected)) return 1;
    if (UuidFromStringW(wide, b) || !equal(b, expected)) return 2;
    for (unsigned i = 0; i < sizeof invalid / sizeof *invalid; ++i) {
        if (UuidFromStringA(invalid[i], a) != 1705) return 10 + i;
        if (!equal(a, expected)) return 20 + i;
    }
    if (UuidFromStringW(L"00112233-4455-6677-8899-aabbccddeef\u0166", b) != 1705 ||
        !equal(b, expected)) return 30;
    if (UuidFromStringA(text, NULL) != 87 || UuidFromStringW(wide, NULL) != 87) return 31;
#ifdef _WIN32
    uint16_t *canonical = NULL;
    if (UuidToStringW(a, &canonical) || !canonical) return 32;
    for (unsigned i = 0; i < 37; ++i)
        if (canonical[i] != wide[i]) return 33;
    if (UuidFromStringW(canonical, b) || !equal(a, b)) return 34;
    if (RpcStringFreeW(&canonical) || canonical) return 35;
#endif
    if (UuidFromStringA(NULL, a) || !equal(a, nil)) return 36;
    if (UuidFromStringW(NULL, b) || !equal(b, nil)) return 37;
    return 0;
}

#ifdef _WIN32
void mainCRTStartup(void) { ExitProcess(check()); }
#else
int main(void) { return (int)check(); }
#endif
