/* Program of linux_call_test.rs. SP points to a list of calls, 64 bytes each:
 * number, six arguments, result. A number of all ones ends the list, and the
 * program writes 1 as its result. It is copied into a page of a program. */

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
2:  mov     x1, #1
    str     x1, [x19, #56]
3:  b       3b
linux_call_test_end:
.text
