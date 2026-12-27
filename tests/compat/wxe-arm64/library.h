// SPDX-License-Identifier: MIT
// Static TLS without a CRT, and what the libraries of this test count.
#pragma once
typedef unsigned int DWORD;
typedef unsigned long long QWORD;

// The index is the reason: process detach, process, thread, thread detach.
typedef struct { int callbacks[4], mains[4], caught, wrong; } State;
enum { FRESH = 1234 };

typedef struct { const void *start, *end; DWORD *index; const void *calls; DWORD zeros, flags; } TlsDirectory;
typedef void (*TlsCallback)(void *, DWORD, void *);

#define STATIC_TLS(callback) \
    DWORD _tls_index; \
    __declspec(allocate(".tls")) char _tls_start = 0; \
    __declspec(allocate(".tls$ZZZ")) char _tls_end = 0; \
    __declspec(allocate(".CRT$XLA")) const TlsCallback first_call = 0; \
    __declspec(allocate(".CRT$XLC")) const TlsCallback own_call = callback; \
    __declspec(allocate(".CRT$XLZ")) const TlsCallback last_call = 0; \
    const TlsDirectory _tls_used = {&_tls_start, &_tls_end, &_tls_index, &first_call + 1, 0, 0};
#pragma section(".tls", long, read, write)
#pragma section(".tls$ZZZ", long, read, write)
#pragma section(".CRT$XLA", long, read)
#pragma section(".CRT$XLC", long, read)
#pragma section(".CRT$XLZ", long, read)
