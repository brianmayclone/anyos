// The only entry of the block. It gives the functions of x86run.h back.
#include "../loader/block.h"
#include "runtime.h"

typedef void Constructor(void);
extern Constructor *const __init_array_start[], *const __init_array_end[];

__attribute__((visibility("default"))) const Block *x86_block(const x86_system *system) {
    static const Block block = {
#define ENTRY(name) .name = x86_##name,
        BLOCK(ENTRY)
#undef ENTRY
    };
    if (host || system->version != X86_SYSTEM_VERSION) return 0;
    host = system;
    for (Constructor *const *c = __init_array_start; c < __init_array_end; c++) (*c)();
    return &block;
}
