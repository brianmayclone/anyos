// SPDX-License-Identifier: MIT
// Put any ordinary file at C:\Case.Name in the disposable guest.
#include <stdint.h>
typedef uint16_t W;
#define IMPORT __declspec(dllimport)
IMPORT unsigned __stdcall SearchPathW(const W *, const W *, const W *, unsigned, W *, W **);
IMPORT unsigned __stdcall GetLastError(void);
IMPORT __declspec(noreturn) void __stdcall ExitProcess(unsigned);
static int same(const W *a, const W *b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return *a == *b;
}
void mainCRTStartup(void) {
    static const W list[] = L"C:\\Missing;C:\\;";
    static const W full[] = L"C:\\Case.Name";
    W out[512], *part = 0;
    unsigned required = sizeof(full) / sizeof(W);
    if (SearchPathW(list, L"Case", L".Name", 0, 0, &part) != required)
        ExitProcess(1);
    out[0] = 'Z';
    if (SearchPathW(list, L"Case", L".Name", required - 1, out, &part) != required || out[0] != 'Z')
        ExitProcess(2);
    if (SearchPathW(list, L"Case", L".Name", required, out, &part) != required - 1 ||
        !same(out, full) || part != out + 3 || !same(part, L"Case.Name"))
        ExitProcess(3);
    if (!SearchPathW(L"C:\\Windows", full, L".exe", 512, out, 0) || !same(out, full))
        ExitProcess(4);
    if (SearchPathW(list, L"Windows", 0, 512, out, 0) || GetLastError() != 2)
        ExitProcess(5);
    if (!SearchPathW(0, L"kernel32", L".dll", 512, out, &part) || !same(part, L"kernel32.dll"))
        ExitProcess(6);
    if (SearchPathW(0, L"does-not-exist-WXE", L".exe", 512, out, 0) || GetLastError() != 2)
        ExitProcess(7);
    ExitProcess(0);
}
