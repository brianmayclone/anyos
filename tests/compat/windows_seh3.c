// SPDX-License-Identifier: MIT
// Let clang generate actual x86 MSVC SEH3 prologues, filters and handlers.
typedef unsigned u32;
__declspec(dllimport) void __stdcall RaiseException(u32, u32, u32, const u32 *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(u32);
unsigned long _exception_code(void);
void *_exception_info(void);
#pragma intrinsic(_exception_code, _exception_info)
static volatile u32 trace;
#define SOFTWARE 0xe0123456u
static int filter(u32 code, const u32 *const *info, u32 step, int action) {
    if (code != SOFTWARE || !info || !info[0] || !info[1] ||
        info[0][0] != code || info[0][4] != 1 || info[0][5] != 42)
        ExitProcess(10);
    trace = trace * 10 + step;
    return action;
}

static __declspec(noinline) void inner(void) {
    const u32 value = 42;
    __try {
        __try {
            RaiseException(SOFTWARE, 0, 1, &value);
        } __except (filter(_exception_code(), _exception_info(), 1, 0)) {
            ExitProcess(11);
        }
    } __finally {
        trace = trace * 10 + 3;
    }
}

static __declspec(noinline) void outer(void) {
    __try {
        __try {
            inner();
            ExitProcess(12);
        } __finally {
            trace = trace * 10 + 4;
        }
    } __except (filter(_exception_code(), _exception_info(), 2, 1)) {
        if (_exception_code() != SOFTWARE) ExitProcess(13);
        trace = trace * 10 + 5;
    }
}

static __declspec(noinline) void resume(void) {
    const u32 value = 42;
    __try {
        RaiseException(SOFTWARE, 0, 1, &value);
        trace = trace * 10 + 7;
    } __except (filter(_exception_code(), _exception_info(), 6, -1)) {
        ExitProcess(14);
    }
}

void mainCRTStartup(void) {
    outer();
    if (trace != 12345) ExitProcess(15);
    resume();
#ifdef SEH4
    void more(void); // windows_seh4.c
    more();
#endif
    ExitProcess(trace == 1234567 ? 0 : 16);
}
