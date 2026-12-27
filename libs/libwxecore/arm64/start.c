// SPDX-License-Identifier: MIT
// Start of the first thread, in ntdll. Libraries first, then the program.
#include "start.h"

extern U32 NtTerminateProcess(void *, U32);

typedef U32 (*Program)(void *peb);
typedef __declspec(noreturn) void (*Exit)(U32 code);

__declspec(noreturn) void wxe_process_start(void *peb, Exit leave, const StartCall *list) {
    U64 refused;
    const StartCall *end = wxe_attach(list, &refused);
    if (!end) {
        NtTerminateProcess((void *)-1, 0xc0000142); // STATUS_DLL_INIT_FAILED
        __builtin_trap();
    }
    leave(((Program)end->call)(peb));
}
