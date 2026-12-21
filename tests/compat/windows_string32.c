// SPDX-License-Identifier: MIT
// WXE PE32 uses UTF-8 for the ANSI code page.
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API int LoadStringA(unsigned, unsigned, char *, int);

void mainCRTStartup(void) {
    unsigned char text[6] = {0, 0, 0, 0, 0, '!'};
    if (LoadStringA(0, 39, (char *)text, 5) != 4 ||
        text[0] != 65 || text[1] != 195 || text[2] != 169 || text[3] != 66 || text[4] || text[5] != 33)
        ExitProcess(1);
    if (LoadStringA(0, 39, (char *)text, 3) != 1 || text[0] != 'A' || text[1])
        ExitProcess(2);
    if (LoadStringA(0, 39, (char *)text, 1) || text[0])
        ExitProcess(3);
    if (LoadStringA(0, 99, (char *)text, 5) || LoadStringA(0, 39, (char *)text, 0))
        ExitProcess(4);
    ExitProcess(0);
}
