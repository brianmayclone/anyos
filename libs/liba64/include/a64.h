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

/* Translated code, shared by the threads that name it in their a64_config and
 * optionally kept in a file. They run the same copy of it, so all of them need
 * the same callbacks, apart from `user`. */
typedef struct a64_cache a64_cache;

/* General registers 0 to 30, then: */
enum { A64_SP = 31, A64_PC, A64_NZCV, A64_FPCR, A64_FPSR, A64_TPIDR, A64_TPIDRRO };

/* Why a64_run returned. The program counter is at the instruction concerned. */
enum {
    A64_STOPPED,    /* a64_stop was called. After a system call: behind it. */
    A64_NO_CODE,    /* fetch refused the address, for example a native function. */
    A64_UNDEFINED,  /* not an instruction this library knows */
    A64_BREAKPOINT, /* BRK */
    A64_FAULT       /* a64_fault said that a64_run returns */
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
    size_t cache_size; /* bytes for translated code, 0 for the default. Of all threads with the same cache. */
    a64_cache *cache;  /* optional, has to outlive the cpu */
    /* Which code goes into the cache: code that is at the same address again
     * and does not change while it is translated. Required with a cache. Short
     * functions there become part of the code that calls them, also without a
     * cache. If the owner changes such code after all, it has to call
     * a64_discard for it. Called often while code is translated. */
    int (*stable)(void *user, uint64_t address);
    int verify;        /* for tests: abort if a cached block is not what a new translation gives */
    int exact_faults;  /* 1: a64_fault works. Costs about a tenth, loops that only
                        * copy take twice as long, so it is off unless asked for. */
    /* Optional: called when fetch refused an address, usually because it is a
     * native function. All registers can be read and changed, also by a64_run
     * for this cpu. Return 1 to go on at the program counter, which has to be
     * set, usually to X30. Return 0 to make a64_run return A64_NO_CODE. */
    int (*call)(void *user, a64_cpu *cpu, uint64_t pc);
} a64_config;

a64_cpu *a64_create(const a64_config *config); /* NULL without memory */
void a64_destroy(a64_cpu *cpu);

int a64_run(a64_cpu *cpu);
/* Make a64_run return soon. Allowed from any thread and from callbacks. */
void a64_stop(a64_cpu *cpu);

/* For a handler of SIGSEGV or SIGBUS on the thread inside a64_run: ip is the
 * instruction pointer of the interrupted context. Needs exact_faults in the
 * configuration, returns 0 otherwise. If an access to memory of
 * the guest failed, this changes ip and returns 1. After the handler a64_run
 * then returns A64_FAULT, with all registers as before that instruction. */
int a64_fault(a64_cpu *cpu, uint64_t *ip);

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
 * Allowed from any thread. The translations in the cache are dropped for all its
 * threads. The others may still finish a block that they are in: tell each of
 * them if that matters, or if they have no cache. */
void a64_discard(a64_cpu *cpu, uint64_t address, size_t length);

a64_cache *a64_cache_create(void);
void a64_cache_destroy(a64_cache *cache);
/* Read a file written earlier, before the first a64_create with this cache.
 * owner identifies what the code belongs to. Returns 0 if the file is empty,
 * damaged, of another owner, translator or processor: then a64_cache_save
 * starts it anew, which must not happen while another process has it open.
 * The file contains code. Whoever can write it decides what the program does. */
int a64_cache_open(a64_cache *cache, int fd, uint64_t owner);
/* The same for a file that other programs may be able to write. Only what was
 * saved with the same key is used. a64_cache_only_read forgets the key, and
 * what was loaded stays usable. */
int a64_cache_open_sealed(a64_cache *cache, int fd, uint64_t owner, const uint8_t key[32]);
/* Append what was translated since. For one thread of one process at a time,
 * other threads may run. Returns the size of the file or -1. */
int64_t a64_cache_save(a64_cache *cache, int fd);
/* This process does not save. Without the call everything that was translated
 * stays in memory until it is saved. */
void a64_cache_only_read(a64_cache *cache);
/* Blocks taken over and blocks added since the start. */
void a64_cache_counts(a64_cache *cache, uint64_t *reused, uint64_t *added);

#ifdef __cplusplus
}
#endif
#endif
