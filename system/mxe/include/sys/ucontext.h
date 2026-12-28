/* Part of the macOS interface that MXE provides. Written from the public
 * documentation. What the handler of a signal gets as its third argument. */
#pragma once
#include <signal.h>
#include <stdint.h>
struct mxe_exception_state { uint64_t __far; uint32_t __esr, __exception; };
#ifdef __aarch64__
struct mxe_thread_state { uint64_t __x[29], __fp, __lr, __sp, __pc; uint32_t __cpsr, __pad; };
struct mxe_float_state { __uint128_t __v[32]; uint32_t __fpsr, __fpcr; };
#else
struct mxe_thread_state {
  uint64_t __rax, __rbx, __rcx, __rdx, __rdi, __rsi, __rbp, __rsp, __r8, __r9, __r10, __r11, __r12, __r13, __r14, __r15;
  uint64_t __rip, __rflags, __cs, __fs, __gs;
};
struct mxe_float_state { uint64_t __words[66]; };
#endif
typedef struct mxe_mcontext { struct mxe_exception_state __es; struct mxe_thread_state __ss; struct mxe_float_state __ns; } *mcontext_t;
typedef struct mxe_ucontext {
  int uc_onstack; sigset_t uc_sigmask; stack_t uc_stack; struct mxe_ucontext *uc_link; size_t uc_mcsize; mcontext_t uc_mcontext;
} ucontext_t;
