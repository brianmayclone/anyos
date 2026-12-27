// SPDX-License-Identifier: MIT
// A library with a TLS callback, static TLS and DllMain. REFUSE builds one
// that does not want to start.
#include "library.h"
#define EXPORT __declspec(dllexport)
__declspec(dllimport) void RaiseException(DWORD, DWORD, DWORD, const QWORD *);

static State state;
static __declspec(thread) int value = FRESH;

static void count(int *slot) { __atomic_fetch_add(slot, 1, __ATOMIC_SEQ_CST); }

static void callback(void *base, DWORD reason, void *reserved) {
    (void)base, (void)reserved;
    count(reason < 4 ? &state.callbacks[reason] : &state.wrong);
    // Windows calls TLS callbacks before DllMain, and the variables are ready.
    if (reason == 1 && state.mains[1]) count(&state.wrong);
    if ((reason == 1 || reason == 2) && value != FRESH) count(&state.wrong);
}
STATIC_TLS(callback)

EXPORT State *wxe_state(void) { return &state; }
EXPORT int *wxe_value(void) { return &value; }

int DllMain(void *base, DWORD reason, void *reserved) {
    (void)reserved;
    count(reason < 4 ? &state.mains[reason] : &state.wrong);
    if (*(unsigned short *)base != 0x5a4d) count(&state.wrong);
    if (reason == 1) {
        __try {
            RaiseException(0xe0001234, 0, 0, 0);
            count(&state.wrong);
        } __except (_exception_code() == 0xe0001234) {
            state.caught++;
        }
    }
#ifdef REFUSE
    return 0;
#else
    return 1;
#endif
}
