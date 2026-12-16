// Freestanding anyOS x86-64 test. Run only on a disposable disk, because
// the desktop persists the last requested resolution in its configuration.
#include <sys/syscall.h>
#include <stdint.h>

static uint64_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

static int change(uint32_t w, uint32_t h) {
    uint32_t mode[2];
    return !call(SYS_SET_RESOLUTION, w, h, 0)
        && !call(SYS_SCREEN_SIZE, (uintptr_t)mode, 0, 0)
        && mode[0] == w && mode[1] == h;
}

static int exercise(void) {
    uint32_t mode[2];
    if (call(SYS_SCREEN_SIZE, (uintptr_t)mode, 0, 0))
        return 1;
    int ok = 1;
    for (int i = 0; i < 6 && ok; ++i) {
        // Let two modes race the display event consumer, then leave
        // enough time for a complete render after every pair.
        ok = change(800, 600) && change(1024, 768);
        call(SYS_SLEEP, 300, 0, 0);
        ok = ok && change(1280, 800);
        call(SYS_SLEEP, 300, 0, 0);
    }
    return change(mode[0], mode[1]) && ok ? 0 : 2;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int result = exercise();
    static const char pass[] = "DISPLAY_MODES_OK\n";
    static const char fail[] = "DISPLAY_MODES_FAILED\n";
    call(SYS_WRITE, 1, (uintptr_t)(result ? fail : pass),
         result ? sizeof(fail) - 1 : sizeof(pass) - 1);
    call(SYS_EXIT, result, 0, 0);
    __builtin_unreachable();
}
