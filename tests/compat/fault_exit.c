#include "native-start.h"
/* Explicit process termination for the x86-64 reaper smoke test. */
__attribute__((noreturn, used)) static void start(void) {
    __builtin_trap();
}
