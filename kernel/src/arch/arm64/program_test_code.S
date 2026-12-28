/* Programs of program_test.rs. They are copied into a page of a program, so
 * they only use addresses relative to the code. SP is 64 bytes of data for
 * each thread: counter in memory, counter in a register, number of a vector
 * register that changed or CLOCK_WRONG. */

.equ CLOCK_WRONG, 99

.section .rodata.program_test, "a"
.balign 16
.global program_test_code
.global program_test_vectors
.global program_test_end

/* Counts in memory and in a register that must survive every interruption. */
.macro COUNT
    ldr     x1, [x19]
    add     x1, x1, #1
    add     x5, x5, #1
    stp     x1, x5, [x19]
.endm

.macro EACH_VECTOR do:vararg
    .irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
    \do \n
    .endr
.endm

/* A value for this thread and this register */
.macro FILL n
    add     x2, x19, #\n
    dup     v\n\().2d, x2
.endm

.macro COMPARE n
    add     x2, x19, #\n
    mov     x3, v\n\().d[0]
    mov     x4, v\n\().d[1]
    cmp     x2, x3
    ccmp    x2, x4, #0, eq
    b.eq    5f
    mov     x6, #(\n + 1)
    str     x6, [x19, #16]
5:
.endm

.arch_extension fp
.arch_extension simd
program_test_code:
    mov     x19, sp
    mov     x7, xzr
    /* The clock of the processors never goes back, wherever the thread runs. */
1:  COUNT
    isb
    mrs     x2, cntvct_el0
    mrs     x3, cntfrq_el0
    cmp     x2, x7
    ccmp    x3, #0, #4, hs
    mov     x7, x2
    b.ne    1b
    mov     x6, #CLOCK_WRONG
    str     x6, [x19, #16]
    b       1b

/* The same with vector registers. Every second thread also calls the kernel. */
program_test_vectors:
    mov     x19, sp
    EACH_VECTOR FILL
2:  tbz     x19, #6, 3f
    mov     x8, #PROGRAM_TEST_CALL
    svc     #0
3:  EACH_VECTOR COMPARE
    COUNT
    b       2b
program_test_end:
.arch_extension nosimd
.arch_extension nofp
.text
