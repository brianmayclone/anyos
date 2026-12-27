/* Program of linux_call_test.rs. SP points to a list of calls, 64 bytes each:
 * number, six arguments, result. A number of all ones ends the list. Then the
 * program makes a child and a thread, which use the 96 bytes behind the list,
 * takes two signals and writes 1 as its result. It is copied into a page of a program. */

/* The seventh call of the list. */
.equ MMAP_RESULT, 6 * 64 + 56

.section .rodata.linux_call_test, "a"
.balign 16
.global linux_call_test_code
.global linux_call_test_end
linux_call_test_code:
    mov     x19, sp
1:  ldr     x8, [x19]
    cmn     x8, #1
    b.eq    2f
    ldp     x0, x1, [x19, #8]
    ldp     x2, x3, [x19, #24]
    ldp     x4, x5, [x19, #40]
    svc     #0
    str     x0, [x19, #56]
    add     x19, x19, #64
    b       1b
2:  add     x20, x19, #64
    /* A child ends with 7, but only if it has the registers of its parent. */
    mov     x21, #0x1234
    msr     tpidr_el0, x21
    mov     x0, #17                 /* SIGCHLD */
    mov     x1, xzr
    mov     x2, xzr
    mov     x3, xzr
    mov     x4, xzr
    mov     x8, #220                /* clone */
    svc     #0
    cbnz    x0, 4f
    mrs     x0, tpidr_el0
    sub     x0, x0, x21
    add     x0, x0, #7
    mov     x8, #94                 /* exit_group */
    svc     #0
4:  str     x0, [x20]
    add     x1, x20, #16
    mov     x2, xzr
    mov     x3, xzr
    mov     x8, #260                /* wait4 */
    svc     #0
    str     x0, [x20, #8]

    /* A thread writes its thread pointer. Its end clears the word at 40. */
    str     w21, [x20, #40]
    mov     x0, #0x0f00
    movk    x0, #0x3d, lsl #16
    add     x1, x20, #1024
    add     x2, x20, #32
    mov     x3, #0x5678
    add     x4, x20, #40
    mov     x8, #220
    svc     #0
    cbnz    x0, 5f
    mrs     x0, tpidr_el0
    str     x0, [x20, #24]
    mov     x8, #93                 /* exit */
    svc     #0
5:  tbnz    x0, #63, 7f
    str     w0, [x20, #36]
6:  ldar    w1, [x4]
    cbnz    w1, 6b
7:
    mrs     x0, tpidrro_el0
    str     w0, [x20, #44]
    /* Two signals, on the memory of the call to mmap. One comes from the
     * program itself, one from a load that the handler skips. Everything is
     * as before afterwards. */
    ldr     x22, [sp, #MMAP_RESULT]
    mov     x23, sp
    add     sp, x22, #8192
    str     xzr, [x20, #48]
    adr     x0, handler
    mov     x1, #0x04000000         /* SA_RESTORER */
    adr     x2, restorer
    stp     x0, x1, [x20, #64]
    stp     x2, xzr, [x20, #80]
    mov     x0, #10                 /* SIGUSR1 */
    bl      catch
    mov     x0, #11                 /* SIGSEGV */
    bl      catch
    mov     x8, #178                /* gettid */
    svc     #0
    mov     x1, #10
    mov     x8, #130                /* tkill */
    svc     #0
    mov     x0, #0x10
    ldr     x0, [x0]
    sub     x0, sp, x22
    add     x0, x0, x21
    str     x0, [x20, #56]
    mov     sp, x23
    mov     x1, #1
    str     x1, [x19, #56]
3:  b       3b

catch:
    add     x1, x20, #64
    mov     x2, xzr
    mov     x3, #8
    mov     x8, #134                /* rt_sigaction */
    svc     #0
    ret
handler:
    ldr     x3, [x20, #48]
    add     x3, x3, x0
    str     x3, [x20, #48]
    mov     x21, xzr
    cmp     x0, #11
    b.ne    8f
    ldr     x3, [x2, #440]          /* pc in ucontext_t */
    add     x3, x3, #4
    str     x3, [x2, #440]
8:  ret
restorer:
    mov     x8, #139                /* rt_sigreturn */
    svc     #0
linux_call_test_end:
.text
