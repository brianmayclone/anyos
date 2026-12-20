// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API int CloseHandle(H);
API U GetLastError(void);
API H CreateTransaction(void *, void *, U, U, U, U, const W *);
API int CommitTransaction(H);
API int RollbackTransaction(H);
API long RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API long RegCreateKeyTransactedW(H, const W *, U, W *, U, U, void *, H *, U *, H, void *);
API long RegCloseKey(H);
API long RegOpenKeyExW(H, const W *, U, U, H *);
API long RegSetValueExW(H, const W *, U, U, const void *, U);
API long RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long RegDeleteKeyW(H, const W *);

static int value(H key, U expected) {
    U data, type, len = sizeof data;
    return !RegQueryValueExW(key, L"alpha", 0, &type, &data, &len) &&
           type == 4 && len == sizeof data && data == expected;
}

void mainCRTStartup(void) {
    H parent, child, tx, normal;
    U disposition, old = 5, next = 37;
    const W *root = L"Software\\AnyOSWXETestTransaction";
    if (RegCreateKeyExW(0x80000001u, root, 0, 0, 0, 15, 0, &parent, &disposition) ||
        disposition != 1) ExitProcess(1);
    if (CreateTransaction(0, 0, 0, 0, 0, 20, 0) != (H)-1 || GetLastError() != 50)
        ExitProcess(2);
    for (U action = 0; action < 3; action++) {
        tx = CreateTransaction(0, 0, 0, 0, 0, 0, 0);
        if (tx == (H)-1 || RegCreateKeyTransactedW(parent, L"Leaf", 0, 0, 0, 3,
            0, &child, &disposition, tx, 0) || disposition != 1) ExitProcess(3);
        if (RegOpenKeyExW(parent, L"Leaf", 0, 3, &normal) != 2 || RegCloseKey(child))
            ExitProcess(4);
        if (action == 1 && !RollbackTransaction(tx)) ExitProcess(5);
        if (action == 2 && !CommitTransaction(tx)) ExitProcess(6);
        if (!CloseHandle(tx) || CommitTransaction(tx)) ExitProcess(7);
    }
    if (RegOpenKeyExW(parent, L"Leaf", 0, 3, &normal) ||
        RegSetValueExW(normal, L"Alpha", 0, 4, &old, 4)) ExitProcess(8);
    for (U action = 0; action < 3; action++) {
        tx = CreateTransaction(0, 0, 0, 0, 0, 0, 0);
        if (RegCreateKeyTransactedW(parent, L"Leaf", 0, 0, 0, 3, 0, &child, &disposition,
            tx, 0) || disposition != 2 || !value(child, old)) ExitProcess(9);
        if (RegSetValueExW(child, L"Alpha", 0, 4, &next, 4) || !value(child, next) ||
            !value(normal, old)) ExitProcess(10);
        if (RegSetValueExW(child, L"Other", 0, 4, &old, 4) != 50 || RegCloseKey(child))
            ExitProcess(11);
        if (action == 1 && !RollbackTransaction(tx)) ExitProcess(12);
        if (action == 2 && (!CommitTransaction(tx) || CommitTransaction(tx))) ExitProcess(13);
        if (!CloseHandle(tx) || !value(normal, action == 2 ? next : old)) ExitProcess(14);
    }
    if (RegCloseKey(normal) || RegDeleteKeyW(parent, L"Leaf") || RegCloseKey(parent) ||
        RegDeleteKeyW(0x80000001u, root)) ExitProcess(15);
    ExitProcess(0);
}
