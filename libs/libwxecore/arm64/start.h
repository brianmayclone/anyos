// SPDX-License-Identifier: MIT
// The kernel's list of library initializers, see
// kernel/src/task/loader/windows/tls/start_arm64.rs.
#pragma once
#include "seh.h"

enum { START_END = 0, START_TLS_CALLBACK = 1, START_DLL_MAIN = 2 };
enum { PROCESS_ATTACH = 1, THREAD_ATTACH = 2, THREAD_DETACH = 3 };
typedef int (*Initializer)(U64 base, U32 reason, void *reserved);
typedef struct { U64 base; Initializer call; U64 kind; } StartCall;
_Static_assert(sizeof(StartCall) == 24, "start list");

// The end of the list, or null if a library refused to start. *base is then
// the library.
static inline const StartCall *wxe_attach(const StartCall *list, U64 *base) {
    for (; list->kind != START_END; list++) {
        int ok = list->call(list->base, PROCESS_ATTACH, 0);
        if (list->kind == START_DLL_MAIN && !ok) {
            *base = list->base;
            return 0;
        }
    }
    return list;
}
