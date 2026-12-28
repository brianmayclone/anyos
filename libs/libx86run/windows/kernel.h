// The services of the kernel and the structures that go with them.
#ifndef X86RUN_KERNEL_H
#define X86RUN_KERNEL_H
#include <stdint.h>

enum {
    TERMINATE_PROCESS = 1, TERMINATE_THREAD = 2, FREE = 10, PROTECT = 11, CONTINUE = 0x13, QUERY_MEMORY = 0x228, UNMAP_VIEW = 0x26f, CREATE_THREAD = 0x27a,
    CALL_OF_PROGRAM = 0x2000, FAULT_ENTRY = 0x2001, FAULT_OF_PROGRAM = 0x2002,
};
enum { RAX, R10, RDX, R8, R9, RSP, RIP, GIVEN }; // of CALL_OF_PROGRAM

static const uint32_t ACCESS_VIOLATION = 0xc0000005, MISALIGNED = 0x80000002, BREAKPOINT = 0x80000003;

typedef struct {
    uint32_t code, flags;
    uint64_t next, address;
    uint32_t count, pad;
    uint64_t info[15];
} Exception;
typedef struct {
    uint32_t flags, cpsr;
    uint64_t x[31], sp, pc;
    __uint128_t v[32];
    uint32_t fpcr, fpsr, debug[30];
} Registers;
_Static_assert(sizeof(Registers) == 0x390, "CONTEXT of ARM64");

typedef struct {
    uint64_t base, allocation;
    uint32_t first_protection, partition;
    uint64_t size;
    uint32_t state, protection, type, pad;
} Region;
enum { COMMITTED = 0x1000, NO_ACCESS = 1, ANY_EXECUTE = 0xf0, WRITE_EXECUTE = 0xc0, GUARD = 0x100 };

enum { TEB_STACK_TOP = 0x08, TEB_SELF = 0x30, TEB_PEB = 0x60 };

// TPIDR_EL0 points here. The kernel reads the first two for an exception.
typedef struct {
    uint64_t top, used;
    struct x86_thread *thread;
    void *block;       // the memory of its stack, unless it is the first thread
    uint64_t function; // of the program, where the thread begins
    uint32_t status;
    int ending;        // the program ended the thread with this status
} Own;

static inline Own *own_get(void) {
    Own *own;
    __asm__("mrs %0, tpidr_el0" : "=r"(own));
    return own;
}
static inline void own_set(Own *own) {
    __asm__ volatile("msr tpidr_el0, %0" : : "r"(own));
}

static inline uint64_t teb(uint32_t at) {
    uint64_t value;
    __asm__ volatile("ldr %0, [x18, %1]" : "=r"(value) : "r"((uint64_t)at) : "memory");
    return value;
}

static inline uint64_t kernel(uint32_t service, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f) {
    register uint64_t x8 __asm__("x8") = service;
    register uint64_t x0 __asm__("x0") = a;
    register uint64_t x1 __asm__("x1") = b;
    register uint64_t x2 __asm__("x2") = c;
    register uint64_t x3 __asm__("x3") = d;
    register uint64_t x4 __asm__("x4") = e;
    register uint64_t x5 __asm__("x5") = f;
    __asm__ volatile("svc #0" : "+r"(x0), "+r"(x1), "+r"(x2), "+r"(x3), "+r"(x4), "+r"(x5) : "r"(x8) : "memory", "cc");
    return x0;
}
#endif
