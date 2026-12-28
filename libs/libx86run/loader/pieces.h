/* Small pieces of memory, for hosts without an allocator of their own. */
#ifndef X86RUN_PIECES_H
#define X86RUN_PIECES_H
#include <x86run_system.h>

void *pieces_take(const x86_system *system, size_t size); /* 16 bytes aligned, or NULL */
void pieces_give(const x86_system *system, void *memory);
#endif
