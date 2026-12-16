/* Explicit process termination for the x86-64 reaper smoke test. */
__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    __builtin_trap();
}
