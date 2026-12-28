// SPDX-License-Identifier: MIT
// The first program for x64 on ARM64: no DLL, only system calls, a TLS
// callback before the entry point, and x87, SSE and atomic instructions.
#include <stdint.h>

enum { ALLOCATE = 9, FREE = 10, PROTECT = 11, QUERY = 0x228, SYSTEM_INFO = 0x229, UNMAP = 0x26f, DEBUG_TEXT = 0x2b2 };
enum { COMMIT = 0x3000, READ_WRITE = 4, EXECUTE_READ = 0x20, PAGE = 4096, ATTACH = 1, RELEASE = 0x8000, RESERVE = 0x2000 };
#define SELF (~0ull)

static uint32_t call(uint32_t service, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f) {
    register uint64_t r10 __asm__("r10") = a;
    register uint64_t r8 __asm__("r8") = c;
    register uint64_t r9 __asm__("r9") = d;
    uint64_t result = service;
    __asm__ volatile("sub $0x38, %%rsp\n mov %4, 0x28(%%rsp)\n mov %5, 0x30(%%rsp)\n syscall\n add $0x38, %%rsp"
                     : "+a"(result), "+r"(r10), "+r"(r8), "+r"(r9)
                     : "D"(e), "S"(f), "d"(b)
                     : "rcx", "r11", "memory", "cc");
    return (uint32_t)result;
}

static __thread volatile int value = 5;
int _tls_index;
int _fltused;
static volatile int early;

static void before(void *module, uint32_t reason, void *context) {
    (void)context;
    if (module && reason == ATTACH && value == 5) early++, value = 6;
}

#pragma section(".tls", read, write)
#pragma section(".tls$ZZZ", read, write)
__declspec(allocate(".tls")) char _tls_start = 0;
__declspec(allocate(".tls$ZZZ")) char _tls_end = 0;
static void (*const callbacks[])(void *, uint32_t, void *) = {before, 0};
const struct {
    void *start, *end, *index;
    const void *callbacks;
    uint32_t zero, flags;
} _tls_used = {&_tls_start, &_tls_end, &_tls_index, callbacks, 0, 0};

// Code that the program writes, protects and calls, twice at the same place
static uint32_t made(uint8_t number) {
    static uint64_t base;
    uint64_t size = PAGE;
    uint32_t old;
    if (!base && call(ALLOCATE, SELF, (uint64_t)&base, 0, (uint64_t)&size, COMMIT, READ_WRITE)) return 0;
    size = PAGE;
    if (call(PROTECT, SELF, (uint64_t)&base, (uint64_t)&size, READ_WRITE, (uint64_t)&old, 0)) return 1;
    volatile uint8_t *code = (uint8_t *)base;
    code[0] = 0xb8, code[1] = number, code[2] = code[3] = code[4] = 0, code[5] = 0xc3; // mov eax, number; ret
    size = PAGE;
    if (call(PROTECT, SELF, (uint64_t)&base, (uint64_t)&size, EXECUTE_READ, (uint64_t)&old, 0)) return 2;
    return ((uint32_t(*)(void))base)();
}

// The translator lies in the same address space. Its return address shows where.
static uint32_t guarded(uint64_t inside) {
    struct {
        uint64_t base, allocation;
        uint32_t first, pad, size_low, size_high, state, protection, type, end;
    } known;
    if (call(QUERY, inside, (uint64_t)&known, sizeof known, 0, 0, 0) != sizeof known || known.state != 0x1000) return 11;
    uint64_t base = known.base, size = 0;
    uint32_t old;
    if (!call(FREE, SELF, (uint64_t)&base, (uint64_t)&size, RELEASE, 0, 0)) return 12;
    size = PAGE;
    if (!call(PROTECT, SELF, (uint64_t)&base, (uint64_t)&size, READ_WRITE, (uint64_t)&old, 0)) return 13;
    if (!call(ALLOCATE, SELF, (uint64_t)&base, 0, (uint64_t)&size, COMMIT, READ_WRITE)) return 14;
    return call(UNMAP, base, 0, 0, 0, 0, 0) ? 15 : 0;
}

// Go and .NET reserve far more than there is, wherever there is room.
static uint32_t large(void) {
    uint64_t base = 0, size = 256ull << 30;
    if (call(ALLOCATE, SELF, (uint64_t)&base, 0, (uint64_t)&size, RESERVE, READ_WRITE) || !base) return 16;
    size = 0;
    return call(FREE, SELF, (uint64_t)&base, (uint64_t)&size, RELEASE, 0, 0) ? 17 : 0;
}

// An x64 program sees an x64 processor, whatever runs it.
static uint32_t processor(const uint8_t *peb) {
    uint32_t info[12] = {0};
    if (!call(SYSTEM_INFO, (uint64_t)info, 0, 0, 0, 0, 0) || info[0] != 9 || info[9] != 8664) return 18;
    const uint16_t *entry = *(const uint16_t **)(*(const uint64_t *)(peb + 0x20) + 0x80);
    static const char wanted[] = "PROCESSOR_ARCHITECTURE=AMD64";
    for (; *entry; entry++) {
        uint32_t same = 0;
        while (same < sizeof wanted && entry[same] == (uint8_t)wanted[same]) same++;
        if (same == sizeof wanted) return 0;
        while (*entry) entry++;
    }
    return 19;
}

uint32_t start(void *peb) {
    uint64_t self, known;
    __asm__("mov %%gs:0x30, %0\n mov %%gs:0x60, %1" : "=r"(self), "=r"(known));
    if (*(uint64_t *)(self + 0x30) != self || known != (uint64_t)peb) return 1;
    if (early != 1 || value != 6) return 2;
    volatile double two = 2;
    double root, slow;
    __asm__("sqrtsd %1, %0" : "=x"(root) : "x"((double)two));
    __asm__("fldl %1\n fsqrt\n fstpl %0" : "=m"(slow) : "m"(two));
    if (root < 1.4142 || root > 1.4143 || slow != root) return 3;
    static volatile long counter;
    for (int i = 0; i < 100000; i++) __atomic_fetch_add(&counter, 1, __ATOMIC_SEQ_CST);
    if (counter != 100000) return 4;
    if (made(77) != 77) return 5;
    if (made(78) != 78) return 6;
    uint32_t open = guarded((uint64_t)__builtin_return_address(0));
    if (!open) open = large();
    if (!open) open = processor(peb);
    if (open) return open;
    call(DEBUG_TEXT, (uint64_t)"wxe-x64first: hello from x64", 0, 0, 0, 0, 0);
    return 42; // the start program ends the process with it
}
