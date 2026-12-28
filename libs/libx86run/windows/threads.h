// Threads of the program. Each has a stack of its own for the ARM64 code.
#ifndef X86RUN_THREADS_H
#define X86RUN_THREADS_H
#include "kernel.h"

enum { PAGE = 4096, RECOVERY = 16 * PAGE };

_Noreturn void end(const char *why, uint32_t status);

// For a new thread that begins at this function of the program: where its ARM64
// stack starts. Zero without memory.
uint64_t *thread_stack(uint64_t function);
void thread_none(uint64_t *stack); // it did not start

// Whether the program ends the calling thread with this service. Then its code
// has to return first, and thread_end follows.
int thread_ends(const uint64_t *given);
_Noreturn void thread_end(void);

_Noreturn void thread_begin(Own *own);
#endif
