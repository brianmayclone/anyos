// SPDX-License-Identifier: MIT
// Availability only. Do not invoke CRT functions through unverified addresses.
#include <stdint.h>
typedef uintptr_t Handle;
#define K __declspec(dllimport) __stdcall
Handle K LoadLibraryW(const unsigned short *);
Handle K GetProcAddress(Handle, const char *);
Handle K GetStdHandle(unsigned);
int K WriteFile(Handle, const void *, unsigned, unsigned *, void *);
void K ExitProcess(unsigned);
static const char *names[] = {
    "_wfindfirst64", "_wfindnext64", "_findclose",
    "_findfirst64", "_findnext64",
    "_wfindfirst64i32", "_wfindnext64i32", "_findfirst64i32", "_findnext64i32"
};
static const unsigned short *dlls[] = {
    L"ucrtbase.dll", L"msvcrt.dll", L"api-ms-win-crt-filesystem-l1-1-0.dll"
};
void mainCRTStartup(void) {
    Handle k = LoadLibraryW(L"kernel32.dll");
    if (!k || !GetProcAddress(k, "FindFirstFileW") || !GetProcAddress(k, "FindNextFileW")
        || !GetProcAddress(k, "FindClose")) ExitProcess(64);
    unsigned missing = 0;
    for (unsigned i = 0; i < sizeof dlls / sizeof *dlls; ++i) {
        char row[] = "CRTLOOKUP 0 0 000000000\n";
        row[10] += i;
        Handle dll = LoadLibraryW(dlls[i]);
        if (dll) {
            row[12] = '1';
            for (unsigned j = 0; j < sizeof names / sizeof *names; ++j) {
                if (GetProcAddress(dll, names[j])) row[14+j] = '1';
                else missing |= 1u << i;
            }
        } else missing |= 8u << i;
        unsigned written = 0;
        if (!WriteFile(GetStdHandle((unsigned)-11), row, sizeof row - 1, &written, 0)
            || written != sizeof row - 1) ExitProcess(65);
    }
    ExitProcess(missing);
}
