// SPDX-License-Identifier: MIT
// Explicit CRT signals, shared by PE32 and PE32+.
#pragma once
typedef void (*Handler)(int);
static Handler handlers[7];
static int signal_slot(int number) {
    static const u8 numbers[] = {2, 4, 8, 11, 15, 21, 22};
    if (number == 6) number = 22; // SIGABRT_COMPAT
    for (int i = 0; i < 7; ++i)
        if (numbers[i] == number) return i;
    return -1;
}
CRT Handler signal(int number, Handler next) {
    int slot = signal_slot(number);
    if (slot < 0 || (uintptr_t)next == 2 || (uintptr_t)next == 3 || (uintptr_t)next == 4) {
        *_errno() = 22;
        return (Handler)(uintptr_t)-1; // SIG_ERR
    }
    return __atomic_exchange_n(&handlers[slot], next, __ATOMIC_ACQ_REL);
}
CRT int raise(int number) {
    int slot = signal_slot(number);
    if (slot < 0) return *_errno() = 22, -1;
    Handler h = __atomic_load_n(&handlers[slot], __ATOMIC_ACQUIRE);
    do {
        if ((uintptr_t)h == 1) return 0; // SIG_IGN stays installed.
        if (!h) ExitProcess(3);
    } while (!__atomic_compare_exchange_n(&handlers[slot], &h, NULL, 0,
                                          __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE));
    h(number);
    return 0;
}
