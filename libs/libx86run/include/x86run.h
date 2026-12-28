/* Runs x86 and x86-64 programs on ARM64. This library only executes their
 * instructions. Loading, memory, system calls and faults belong to the caller.
 *
 * A guest address is a host address. A guest of 32 bits lives below 4 GiB.
 * Settings hold for the whole host process, so it runs guests of one width. */
#ifndef X86RUN_H
#define X86RUN_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct x86_process x86_process;
typedef struct x86_thread x86_thread;

enum { X86_RAX, X86_RCX, X86_RDX, X86_RBX, X86_RSP, X86_RBP, X86_RSI, X86_RDI };

typedef struct {
    uint64_t rip, reg[16]; /* in the order of the processor, see above */
    uint64_t fs_base, gs_base;
    uint32_t eflags, mxcsr;
    uint16_t cs, ds, es, fs, gs, ss;
    uint16_t x87_control, x87_status;
    uint8_t x87_used; /* one bit for each register, as FXSAVE stores it */
    uint8_t x87[8][16];
    uint8_t xmm[16][16], ymm_high[16][16];
} x86_state;

enum x86_reason {
    X86_CALL,  /* on_call asked to leave */
    X86_TRAP,  /* the guest ran an instruction that traps, such as INT3 */
    X86_FAULT, /* a memory access failed, see x86_fault */
    X86_STOP, /* x86_stop was called */
};

typedef struct {
    enum x86_reason reason;
    uint32_t trap, error;      /* as the processor would report them */
    uint64_t address, host_pc; /* of the memory access that failed */
} x86_event;

typedef struct {
    int wide;      /* 64 bits */
    int unordered; /* faster, but only right for programs with one thread */
    int short_x87; /* faster and inexact: x87 with 64 bits instead of 80 */
    void *user;
    /* After SYSCALL, SYSENTER or INT 0x80. The state may be read and changed.
     * Return 0 to go on in the guest, otherwise x86_run returns. */
    int (*on_call)(void *user, x86_thread *thread);
    /* The mapping that holds this address, if the guest may execute it. */
    int (*executable)(void *user, uint64_t address, uint64_t *start, uint64_t *size, int *writable);
} x86_config;

/* All functions that can fail return NULL. */
x86_process *x86_process_create(const x86_config *config);
void x86_process_destroy(x86_process *process); /* after all of its threads */

/* The host thread that calls x86_run executes the guest thread. */
x86_thread *x86_thread_create(x86_process *process, const x86_state *state, void *user);
void x86_thread_destroy(x86_thread *thread);
void *x86_thread_user(x86_thread *thread);

/* Only while the thread does not run, or from its own on_call. */
void x86_get_state(x86_thread *thread, x86_state *state);
void x86_set_state(x86_thread *thread, const x86_state *state);

/* Not again for the same thread before it returned, so not from on_call. */
void x86_run(x86_thread *thread, x86_event *event);

/* From any host thread: x86_run soon returns with X86_STOP and an exact state,
 * now or, if the thread is not in the guest, when it comes back there.
 * Whoever wants to end a thread has to stop it like this first. A thread that
 * ends inside of the translator may hold a lock that others wait for. */
void x86_stop(x86_thread *thread);

/* Registers of the host at a fault. */
typedef struct {
    uint64_t x[31], sp, pc, pstate;
    __uint128_t v[32];
} x86_host;

enum x86_fault_kind { X86_FAULT_ACCESS, X86_FAULT_ALIGNMENT, X86_FAULT_BREAK /* BRK */ };
enum x86_fault_result {
    X86_FOREIGN, /* the fault does not come from the guest */
    X86_RESUME,  /* go on with the changed registers */
    X86_BROKEN,  /* the translator itself failed. The program cannot go on. */
};
/* For the fault handler of the caller, on the thread that failed. After
 * X86_RESUME it returns to the changed registers. An access that is only
 * misaligned has then been done. The error is that of an x86 page fault: 1 the
 * page is there, 2 a write, 4 from user mode, 16 no permission to execute. A
 * change with LOCK counts as a write, also if the caller says otherwise.
 * For any other fault of the guest x86_run returns, and the state is the one
 * before the instruction that failed. When code may not run, 1 is never set,
 * since the translator does not know whether the page is there. */
/* * Translated code holds no lock of the translator, so this never waits for one
 * of its own thread. */
enum x86_fault_result x86_fault(x86_thread *thread, x86_host *host, enum x86_fault_kind kind, uint64_t address, uint32_t error);

/* Where the code of the translator itself lies, for reports of a crash. */
uint64_t x86_translator(uint64_t *size);

/* Forget translations after the guest changed or unmapped code. */
void x86_invalidate(x86_process *process, uint64_t start, uint64_t size);

#ifdef __cplusplus
}
#endif
#endif
