// SPDX-License-Identifier: MIT
// PE32 CRT parameter validation. All built-in CRT names share this state.
#include "runtime.h"

extern u32 __stdcall GetCurrentProcess(void);
extern int __stdcall TerminateProcess(u32, u32);

typedef void (__cdecl *InvalidHandler)(const u16 *, const u16 *, const u16 *, u32, uintptr_t);
static InvalidHandler process_handler;

// Zero-initialized PE32 thread storage between strtok (0x848) and INF (0x850).
static InvalidHandler *local_slot(void) {
    return PTR(teb() + 0x84c);
}

CRT InvalidHandler _set_invalid_parameter_handler(InvalidHandler next) {
    return __atomic_exchange_n(&process_handler, next, __ATOMIC_ACQ_REL);
}

CRT InvalidHandler _get_invalid_parameter_handler(void) {
    return __atomic_load_n(&process_handler, __ATOMIC_ACQUIRE);
}

CRT InvalidHandler _set_thread_local_invalid_parameter_handler(InvalidHandler next) {
    InvalidHandler *slot = local_slot();
    InvalidHandler previous = *slot;
    *slot = next;
    return previous;
}

CRT InvalidHandler _get_thread_local_invalid_parameter_handler(void) {
    return *local_slot();
}

CRT __declspec(noreturn) void _invoke_watson(const u16 *expression, const u16 *function,
                                            const u16 *file, u32 line, uintptr_t reserved) {
    (void)expression;
    (void)function;
    (void)file;
    (void)line;
    (void)reserved;
    for (;;) TerminateProcess(GetCurrentProcess(), 0xc0000417); // STATUS_INVALID_CRUNTIME_PARAMETER
}

CRT void _invalid_parameter(const u16 *expression, const u16 *function, const u16 *file,
                            u32 line, uintptr_t reserved) {
    InvalidHandler handler = _get_thread_local_invalid_parameter_handler();
    if (!handler) handler = _get_invalid_parameter_handler();
    if (!handler) _invoke_watson(expression, function, file, line, reserved);
    handler(expression, function, file, line, reserved);
}

CRT void _invalid_parameter_noinfo(void) {
    _invalid_parameter(NULL, NULL, NULL, 0, 0);
}

CRT __declspec(noreturn) void _invalid_parameter_noinfo_noreturn(void) {
    _invalid_parameter_noinfo();
    _invoke_watson(NULL, NULL, NULL, 0, 0);
}
