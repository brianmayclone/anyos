// SPDX-License-Identifier: MIT
// Exceptions have to cross frames of the WXE runtime. Exit 0, or the failing line.
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(unsigned);
API __declspec(noreturn) void RpcRaiseException(unsigned);
API void RaiseException(unsigned, unsigned, unsigned, const void *);
API int EnumSystemLocalesW(int (*)(unsigned short *), unsigned);
unsigned long _exception_code(void);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static volatile int cleaned;

static int raise_here(unsigned short *name) {
    (void)name;
    RaiseException(0xe0001234, 0, 0, 0);
    return 1;
}
static void enumerate(void) {
    __try {
        EnumSystemLocalesW(raise_here, 1);
    } __finally {
        ++cleaned;
    }
}

void start(void) {
    volatile unsigned code = 0;
    __try {
        RpcRaiseException(1722);
    } __except (_exception_code() == 1722) {
        code = _exception_code();
    }
    CHECK(code == 1722);
    __try {
        enumerate();
    } __except (1) {
        code = _exception_code();
    }
    CHECK(code == 0xe0001234 && cleaned == 1);
    ExitProcess(0);
}
