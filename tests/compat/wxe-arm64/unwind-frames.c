// SPDX-License-Identifier: MIT
// Ask Clang to save nonvolatile registers, without providing unwind metadata.
// These frames are inspected as data. They are never called.
#ifdef FRAMED
__declspec(dllexport) void paired(void) {
    __asm__ volatile ("nop\nnop" ::: "x19", "x20", "x30", "v8", "v9");
}
#else
__declspec(dllexport) void packed(void) {
    __asm__ volatile ("nop\nnop" ::: "x19", "x20", "x21", "x22", "x30");
}

__declspec(dllexport) void vector(void) {
    __asm__ volatile ("nop\nnop" ::: "x19", "x20", "x30", "v8", "v9", "v10");
}

__declspec(dllexport) void large(void) {
    volatile char buf[16384];
    buf[11] = 3;
    __asm__ volatile ("nop\nnop" :: "r"(buf) : "x19", "x20", "x30", "v8", "v9");
}

__declspec(dllexport) void small(void) {
    volatile char buf[112];
    buf[11] = 3;
    __asm__ volatile ("nop\nnop" :: "r"(buf) : "x19", "x20", "x30", "v8", "v9");
}
#endif
