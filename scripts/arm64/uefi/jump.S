.section .rdata,"dr"
.p2align 4
.globl payload
payload:
.incbin "kernel.bin"
.globl payload_end
payload_end:

.text
.globl enter_kernel
// UEFI runs identity mapped. No stack accesses after switching off translation.
// x0 = handoff, x1 = physical kernel entry, x2 = first byte beyond payload RAM.
enter_kernel:
    msr daifset, #15
    mrs x3, ctr_el0
    ubfx x3, x3, #16, #4
    mov x4, #4
    lsl x4, x4, x3
    mov x5, x0
1:  dc civac, x5
    add x5, x5, x4
    cmp x5, x2
    b.lo 1b
    dsb sy
    ic iallu
    dsb sy
    isb
    mrs x3, CurrentEL
    cmp x3, #8
    b.eq 2f
    mrs x3, sctlr_el1
    bic x3, x3, #1
    bic x3, x3, #4
    bic x3, x3, #4096
    msr sctlr_el1, x3
    isb
    br x1
2:  mrs x3, sctlr_el2
    bic x3, x3, #1
    bic x3, x3, #4
    bic x3, x3, #4096
    msr sctlr_el2, x3
    isb
    br x1
