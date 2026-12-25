// SPDX-License-Identifier: MIT
// CryptBinaryToString and CryptStringToBinary in their common formats.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
API(int) CryptBinaryToStringA(const uint8_t *, U, U, char *, U *);
API(int) CryptBinaryToStringW(const uint8_t *, U, U, uint16_t *, U *);
API(int) CryptStringToBinaryA(const char *, U, U, uint8_t *, U *, U *, U *);
API(int) CryptStringToBinaryW(const uint16_t *, U, U, uint8_t *, U *, U *, U *);
API(U) GetLastError(void);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static char text[512];
static const uint8_t data[] = {0xfb, 0xff, 0xfe, 'h', 'e', 'l', 'l', 'o'};
static const char *encode(U bytes, U flags) {
    U n = 0, size;
    CHECK(CryptBinaryToStringA(data, bytes, flags, 0, &n) && n <= sizeof text);
    size = n;
    CHECK(CryptBinaryToStringA(data, bytes, flags, text, &n) && n == size - 1);
    return text;
}
void mainCRTStartup(void) {
    enum { NOCRLF = 0x40000000 };
    const U nocr = 0x80000000;
    CHECK(same(encode(8, 1), "+//+aGVsbG8=\r\n"));
    CHECK(same(encode(8, 1 | nocr), "+//+aGVsbG8=\n") && same(encode(7, 1 | NOCRLF), "+//+aGVsbA=="));
    CHECK(same(encode(8, 13), "-__-aGVsbG8"));
    CHECK(same(encode(4, 0), "-----BEGIN CERTIFICATE-----\r\n+//+aA==\r\n-----END CERTIFICATE-----\r\n"));
    CHECK(same(encode(8, 12 | NOCRLF), "fbfffe68656c6c6f") && same(encode(3, 4 | NOCRLF), "fb ff fe"));

    U n = 5, skip = 9, used = 9;
    uint16_t wide[32];
    CHECK(!CryptBinaryToStringW(data, 8, 12 | NOCRLF, wide, &n) && GetLastError() == 234 && n == 17);
    n = 32;
    CHECK(CryptBinaryToStringW(data, 8, 12 | NOCRLF, wide, &n) && n == 16 && wide[0] == 'f' && wide[15] == 'f' && !wide[16]);
    uint8_t back[64];
    n = sizeof back;
    CHECK(CryptStringToBinaryW(wide, 0, 12, back, &n, 0, 0) && n == 8 && back[0] == 0xfb && back[7] == 'o');

    static const char pem[] = "note\n-----BEGIN CERTIFICATE-----\r\n+//+aGVs\r\nbG8=\r\n-----END CERTIFICATE-----\r\n";
    n = 0;
    CHECK(CryptStringToBinaryA(pem, 0, 6, 0, &n, 0, 0) && n == 8);
    n = 3;
    CHECK(!CryptStringToBinaryA(pem, 0, 6, back, &n, 0, 0) && GetLastError() == 234 && n == 8);
    CHECK(CryptStringToBinaryA(pem, 0, 6, back, &n, &skip, &used) && n == 8 && skip == 5 && !used && back[3] == 'h');
    n = sizeof back;
    CHECK(CryptStringToBinaryA("aGVsbG8=", 8, 6, back, &n, &skip, &used) && n == 5 && !skip && used == 1 && back[4] == 'o');
    n = sizeof back;
    CHECK(!CryptStringToBinaryA("aGV%", 4, 1, back, &n, 0, 0) && GetLastError() == 13);
    ExitProcess(0);
}
