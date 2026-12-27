// SPDX-License-Identifier: MIT
// EXE-side support for freestanding MSVC-ABI guests without vcruntime.lib.
// Link /include:_tls_used. Clang emits a section-relative access through
// TEB->ThreadLocalStoragePointer[_tls_index] for each dynamic local static.
// The conservative INT_MIN epoch forces an acquire check in the shared
// helper even after initialization, without assuming a DLL's TLS index.
#include <stdint.h>
#include "cxxrt_type.h"

#pragma section(".tls", read, write)
#pragma section(".tls$ZZZ", read, write)
__declspec(allocate(".tls")) int _Init_thread_epoch = INT32_MIN;
__declspec(allocate(".tls$ZZZ")) unsigned char tls_end;
unsigned _tls_index;
const struct {
    const void *start, *end;
    unsigned *index;
    const void *callbacks;
    unsigned zero_fill, flags;
} _tls_used = {&_Init_thread_epoch, &tls_end, &_tls_index, 0, 0, 0};
