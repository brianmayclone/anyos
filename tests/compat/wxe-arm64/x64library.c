// SPDX-License-Identifier: MIT
// The library of x64libraries.c
static int attached;
static __thread volatile int variable = 7;
int _tls_index;
int _fltused;

#pragma section(".tls", read, write)
#pragma section(".tls$ZZZ", read, write)
__declspec(allocate(".tls")) char _tls_start = 0;
__declspec(allocate(".tls$ZZZ")) char _tls_end = 0;
const struct {
    void *start, *end, *index;
    const void *callbacks;
    unsigned zero, flags;
} _tls_used = {&_tls_start, &_tls_end, &_tls_index, 0, 0, 0};

int DllMain(void *module, unsigned reason, void *context) {
    (void)context;
    if (reason == 1 && module) attached++;
#ifdef REFUSE
    return 0;
#else
    return 1;
#endif
}

__declspec(dllexport) int library_attached(void) { return attached; }
__declspec(dllexport) int library_variable(void) { return variable; }
