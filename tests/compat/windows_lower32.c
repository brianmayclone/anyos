// SPDX-License-Identifier: MIT
// PE32 User32 counted case mapping, UTF-8 ACP.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U CharLowerBuffA(char *, U);

void mainCRTStartup(void) {
    // The following byte is an upper-case guard, not a terminator.
    char bytes[] = "XABC\0I9ZQ";
    if (CharLowerBuffA(bytes + 1, 0) || bytes[1] != 'A') ExitProcess(10);
    if (CharLowerBuffA(bytes + 1, 7) != 7) ExitProcess(11);
    for (U i = 0; i < sizeof bytes; ++i)
        if (bytes[i] != "Xabc\0i9zQ"[i]) ExitProcess(12);

    // U+00C4, U+03A9, a supplementary symbol and a final ASCII character.
    char ansi[] = "Y\xc3\x84\xce\xa9\xf0\x9f\x98\x80" "AY";
    if (CharLowerBuffA(ansi + 1, 9) != 9) ExitProcess(13);
    for (U i = 0; i < sizeof ansi; ++i)
        if (ansi[i] != "Y\xc3\xa4\xcf\x89\xf0\x9f\x98\x80" "aY"[i]) ExitProcess(14);

    // A byte just beyond the span would complete an uppercase UTF-8 character.
    char split[] = "XA\xc3\x84Z";
    if (CharLowerBuffA(split + 1, 2) != 2 || split[0] != 'X' || split[1] != 'a' ||
        (uint8_t)split[2] != 0xc3 || (uint8_t)split[3] != 0x84 || split[4] != 'Z') ExitProcess(15);
    if (CharLowerBuffA(0, 0)) ExitProcess(16);
    ExitProcess(0);
}
