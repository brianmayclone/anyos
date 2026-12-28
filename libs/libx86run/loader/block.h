// What the block and its loader share.
#pragma once
#include <x86run.h>
#include <x86run_system.h>

// All functions of x86run.h.
#define BLOCK(X)                                                                                                       \
    X(process_create)                                                                                                  \
    X(process_destroy) X(thread_create) X(thread_destroy) X(thread_user) X(get_state) X(set_state) X(run) X(stop)      \
        X(fault) X(translator) X(invalidate)

typedef struct {
#define ENTRY(name) __typeof__(x86_##name) *name;
    BLOCK(ENTRY)
#undef ENTRY
} Block;

typedef const Block *BlockStart(const x86_system *system);
