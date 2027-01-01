// SPDX-License-Identifier: MIT
// What the 64-bit D3DX libraries of Microsoft import from msvcrt.dll besides
// the usual functions. Exit 0 on success, otherwise the failing line.
#include <stddef.h>
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(unsigned);
API char *__pioinfo[64];
API char __badioinfo[64];
API int isleadbyte(int);
API char *_strdate(char *), *_strtime(char *);
extern void *(*const new_entry)(size_t) __asm__("__imp_??2@YAPEAX_K@Z");
extern void (*const delete_entry)(void *) __asm__("__imp_??3@YAXPEAX@Z");
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)

static int like(const char *text, char mark) { // 12?34?56
    for (int i = 0; i < 8; ++i)
        if (i % 3 == 2 ? text[i] != mark : text[i] < '0' || text[i] > '9') return 0;
    return !text[8];
}
void mainCRTStartup(void) {
    char *block = new_entry(100000), text[9];
    CHECK(block);
    block[0] = block[99999] = 1;
    delete_entry(block);
    delete_entry(NULL);
    for (int file = 0; file < 64 * 32; ++file) // the kind of each handle: no text
        CHECK(!(__pioinfo[file >> 5][(file & 31) * 0x40 + 0x38] & 0x7f));
    CHECK(*(long long *)__badioinfo == -1);
    CHECK(!isleadbyte('A') && !isleadbyte(0xe4));
    CHECK(_strdate(text) == text && like(text, '/'));
    CHECK(_strtime(text) == text && like(text, ':'));
    ExitProcess(0);
}
