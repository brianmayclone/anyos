// SPDX-License-Identifier: MIT
#include <stdint.h>
#include <stddef.h>

typedef uint16_t W;
__declspec(dllimport) int _wcsupr_s(W *, size_t);
__declspec(dllimport) int _wcslwr_s(W *, size_t);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
void mainCRTStartup(void) {
    W text[] = {'a', 0xe4, 0x3c9, 0x44f, 0xdf, 0xd812, 0, 'Z'};
    if (_wcsupr_s(text, 7) || text[0] != 'A' || text[1] != 0xc4 || text[2] != 0x3a9 ||
        text[3] != 0x42f || text[4] != 0xdf || text[5] != 0xd812 || text[6] || text[7] != 'Z')
        ExitProcess(1);
    if (_wcslwr_s(text, 8) || text[0] != 'a' || text[1] != 0xe4 || text[2] != 0x3c9 ||
        text[3] != 0x44f || text[4] != 0xdf || text[5] != 0xd812 || text[6] || text[7] != 'Z')
        ExitProcess(2);
    if (_wcslwr_s(0, 3) != 22 || _wcsupr_s(text, 0) != 22 || text[0] != 'a')
        ExitProcess(3);
    if (_wcsupr_s(text, 6) != 34 || text[0] || text[1] != 0xe4 || text[5] != 0xd812)
        ExitProcess(4);
    if (_wcslwr_s(text, 1))
        ExitProcess(5);
    ExitProcess(0);
}
