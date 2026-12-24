// SPDX-License-Identifier: MIT
// An installer asks for hundreds of products in a row. Every answer may take a
// helper process, and none of them may leave memory behind in the kernel.
typedef unsigned short Unit;
#define API __declspec(dllimport)
API int __stdcall MsiQueryProductStateW(const Unit *);
API unsigned __stdcall MsiGetProductInfoW(const Unit *, const Unit *, Unit *, unsigned *);
API __declspec(noreturn) void __stdcall ExitProcess(unsigned);
void __stdcall mainCRTStartup(void) {
    static Unit code[] = L"{00000000-1111-2222-3333-444444444444}";
    for (unsigned i = 0; i < 500; ++i) {
        for (unsigned j = 0, n = i; j < 4; ++j, n >>= 4) code[8 - j] = (Unit)("0123456789ABCDEF"[n & 15]);
        if (i % 2 ? MsiQueryProductStateW(code) != -1 : MsiGetProductInfoW(code, L"VersionString", 0, 0) != 1605)
            ExitProcess(1 + i);
    }
    ExitProcess(0);
}
