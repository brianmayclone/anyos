// SPDX-License-Identifier: MIT
// Windows ARM64 keeps the TEB in X18. Never migrate X18 with a stack.
static uint8_t *current_teb(void) {
    uint8_t *teb;
    __asm__ volatile("mov %0, x18" : "=r"(teb));
    return teb;
}
#define TEB(type, offset) (*(type *)(current_teb() + (offset)))
enum { STACK_BASE = 8, STACK_LIMIT = 16, FIBER_DATA = 32, STACK_BOTTOM = 0x1478, FIBER_FLAGS = 0x17ee };
static void release_values(Fiber *);

// X19..X30, low halves of V8..V15 and floating-point state. AAPCS64
// requires a multiple of 16 bytes at every SP-based memory access.
enum { SAVED = 22 };
__attribute__((naked)) static void change(uintptr_t *from, uintptr_t to) {
    __asm__(
        "stp x19,x20,[sp,#-176]!\n stp x21,x22,[sp,#16]\n"
        "stp x23,x24,[sp,#32]\n stp x25,x26,[sp,#48]\n"
        "stp x27,x28,[sp,#64]\n stp x29,x30,[sp,#80]\n"
        "stp d8,d9,[sp,#96]\n stp d10,d11,[sp,#112]\n"
        "stp d12,d13,[sp,#128]\n stp d14,d15,[sp,#144]\n"
        "mrs x2,fpcr\n mrs x3,fpsr\n stp x2,x3,[sp,#160]\n"
        "mov x2,sp\n str x2,[x0]\n mov sp,x1\n"
        "ldp x2,x3,[sp,#160]\n msr fpcr,x2\n msr fpsr,x3\n"
        "ldp d12,d13,[sp,#128]\n ldp d14,d15,[sp,#144]\n"
        "ldp d8,d9,[sp,#96]\n ldp d10,d11,[sp,#112]\n"
        "ldp x27,x28,[sp,#64]\n ldp x29,x30,[sp,#80]\n"
        "ldp x23,x24,[sp,#32]\n ldp x25,x26,[sp,#48]\n"
        "ldp x21,x22,[sp,#16]\n ldp x19,x20,[sp],#176\n ret");
}

// A fresh stack has no caller. Leave a null LR for exception unwinding.
__attribute__((naked)) static void first_entry(void) {
    __asm__("mov x30,xzr\n br x19");
}
