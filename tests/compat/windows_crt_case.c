// SPDX-License-Identifier: MIT
#include <stdint.h>
#include <stddef.h>

typedef uint16_t W;
__declspec(dllimport) int _wcsupr_s(W *, size_t);
__declspec(dllimport) int _wcslwr_s(W *, size_t);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#ifdef _WIN64
__declspec(dllimport) int _strupr_s(char *, size_t);
__declspec(dllimport) int _splitpath_s(const char *, char *, size_t, char *, size_t,
                                     char *, size_t, char *, size_t);
__declspec(dllimport) int _wsplitpath_s(const W *, W *, size_t, W *, size_t,
                                      W *, size_t, W *, size_t);

static void checked_names(void) {
    char text[] = {'z', (char)0xe4, 'b', 0, '!'};
    char drive[3], dir[6], name[5], ext[3];
    W wide[5];
    int upper = _strupr_s(text, 4);
    int split = _splitpath_s("C:/d.e\\ab.c.x", drive, 3, dir, 6, name, 5, ext, 3);
    if (upper || text[0] != 'Z' || text[1] != (char)0xe4 || text[2] != 'B' || text[3] || text[4] != '!')
        ExitProcess(6);
    if (split || drive[0] != 'C' || drive[1] != ':' || drive[2] || dir[0] != '/' ||
        dir[4] != '\\' || dir[5] || name[0] != 'a' || name[2] != '.' || name[3] != 'c' ||
        name[4] || ext[0] != '.' || ext[1] != 'x' || ext[2])
        ExitProcess(7);
    if (_strupr_s(0, 3) != 22 || _strupr_s(text, 0) != 22 || text[0] != 'Z' ||
        _strupr_s(text, 3) != 34 || text[0] || text[2] != 'B')
        ExitProcess(8);
    if (_splitpath_s("C:/d.e\\ab.c.x", drive, 3, dir, 6, name, 4, ext, 3) != 34 ||
        drive[0] || dir[0] || name[0] || ext[0])
        ExitProcess(9);
    if (_splitpath_s("a.b/file", 0, 0, 0, 0, name, 5, ext, 3) ||
        name[0] != 'f' || name[3] != 'e' || name[4] || ext[0] ||
        _splitpath_s("a", 0, 1, 0, 0, name, 5, 0, 0) != 22 || name[0])
        ExitProcess(10);
    if (_wsplitpath_s(L"dir/\u00e4b.c.x", 0, 0, 0, 0, wide, 5, 0, 0) ||
        wide[0] != 0xe4 || wide[2] != '.' || wide[3] != 'c' || wide[4])
        ExitProcess(11);
}
#endif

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
#ifdef _WIN64
    checked_names();
#endif
    ExitProcess(0);
}
