// SPDX-License-Identifier: MIT
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef uint16_t W;
API int MultiByteToWideChar(unsigned, unsigned, const char *, int, W *, int);
API unsigned GetLastError(void);
API void SetLastError(unsigned);
API __declspec(noreturn) void ExitProcess(unsigned);

static int check(unsigned page, const char *input, int len, const W *expected, int units) {
    W buf[12];
    for (int cap = 0; cap <= units; ++cap) {
        for (int i = 0; i < 12; ++i) buf[i] = 0x7e7e;
        SetLastError(986);
        int n = MultiByteToWideChar(page, 0, input, len, buf, cap);
        if (!cap || cap == units) {
            if (n != units || GetLastError() != 986) return 1;
        } else if (n || GetLastError() != 122) return 2;
        for (int i = 0; i < 12; ++i)
            if (buf[i] != (i < cap ? expected[i] : 0x7e7e)) return 3;
    }
    return 0;
}

void mainCRTStartup(void) {
    static const W utf16[] = {'a', 0x20ac, 0xd83d, 0xde03, 'b', 0};
    W out[5] = {0, 0, 0, 0xaaaa, 0xbbbb};
    if (check(0, "Sample", -1, L"Sample", 7)) ExitProcess(1);
    if (check(1252, "X\x80", -1, L"X\u20ac", 3)) ExitProcess(2);
    if (check(65001, "a\xe2\x82\xac\xf0\x9f\x98\x83" "b", -1, utf16, 6)) ExitProcess(3);
    if (check(65001, "a\0b", 3, L"a\0b", 3)) ExitProcess(4);
    if (MultiByteToWideChar(65001, 8, "Q\xff", -1, out, 5) || GetLastError() != 1113 ||
        out[0] != 'Q' || out[1] != 0xfffd || out[2] || out[3] != 0xaaaa) ExitProcess(5);
    if (MultiByteToWideChar(65001, 0, "Q", 0, out, 5) || GetLastError() != 87) ExitProcess(6);
    if (MultiByteToWideChar(65001, 0, "Q", -1, 0, 5) || GetLastError() != 87) ExitProcess(7);
    if (MultiByteToWideChar(65001, 0, "Q", -1, out, -1) || GetLastError() != 87) ExitProcess(8);
    ExitProcess(0);
}
