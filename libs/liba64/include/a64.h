/* Runs ARM64 user code inside an x86-64 process.
 *
 * The library knows nothing about the system the code was written for.
 * Guest addresses are host addresses: the owner of the process maps memory,
 * and translated code accesses it directly. Nothing depends on a page size.
 */
#ifndef ANYOS_A64_H
#define ANYOS_A64_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The state of one guest thread. Used by one host thread at a time. */
typedef struct a64_cpu a64_cpu;

/* General registers 0 to 30, then: */
enum { A64_SP = 31, A64_PC, A64_NZCV, A64_FPCR, A64_FPSR, A64_TPIDR, A64_TPIDRRO };

/* Why a64_run returned. The program counter is at the instruction concerned. */
enum {
    A64_STOPPED,    /* a64_stop was called. After a system call: behind it. */
    A64_NO_CODE,    /* fetch refused the address, for example a native function. */
    A64_UNDEFINED,  /* not an instruction this library knows */
    A64_BREAKPOINT  /* BRK */
};

typedef struct {
    size_t size;       /* sizeof(a64_config) */
    void *user;        /* passed to every callback */
    /* SVC. All registers can be read and changed. Required. */
    void (*svc)(void *user, a64_cpu *cpu, uint32_t immediate);
    /* Return 0 if there is no ARM64 code at this address. Without the
     * callback every address is read. */
    int (*fetch)(void *user, uint64_t address, uint32_t *instruction);
    /* The guest asks to drop translations of changed code (IC IVAU). Other
     * threads have their own translations: tell them too. Without the
     * callback only this thread drops them. */
    void (*code_changed)(void *user, a64_cpu *cpu, uint64_t address, size_t length);
    size_t cache_size; /* bytes for translated code, 0 for the default */
} a64_config;

a64_cpu *a64_create(const a64_config *config); /* NULL without memory */
void a64_destroy(a64_cpu *cpu);

int a64_run(a64_cpu *cpu);
/* Make a64_run return soon. Allowed from any thread and from callbacks. */
void a64_stop(a64_cpu *cpu);

/* Not while the guest runs, except inside a callback. */
uint64_t a64_get(const a64_cpu *cpu, int reg);
void a64_set(a64_cpu *cpu, int reg, uint64_t value);
void a64_get_vector(const a64_cpu *cpu, int reg, uint64_t value[2]);
void a64_set_vector(a64_cpu *cpu, int reg, const uint64_t value[2]);

/* The registers themselves, for owners that cross often: X0 to X30, SP and PC
 * by their numbers, and 32 vectors. The addresses stay the same for the life
 * of the cpu. The same rule applies. */
uint64_t *a64_registers(a64_cpu *cpu);
uint64_t (*a64_vectors(a64_cpu *cpu))[2];

/* Drop translations of a range after code there was changed or unmapped.
 * Allowed from any thread. */
void a64_discard(a64_cpu *cpu, uint64_t address, size_t length);

#ifdef __cplusplus
}
#endif
#endif
