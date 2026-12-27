// SPDX-License-Identifier: MIT
// Windows ARM64 FH4 contribution. Clang emits FH3 by default. Keep the
// standard int ThrowInfo layout, with compressed FH4 maps for the caller.
.text
.globl check_fh4
.p2align 2
check_fh4:
.seh_proc check_fh4
    .seh_handler __CxxFrameHandler4, @unwind, @except
    stp x29, x30, [sp, #-32]!
    .seh_save_fplr_x 32
    mov x29, sp
    .seh_set_fp
    .seh_endprologue
    str wzr, [x29, #16]
    mov w8, #41
    str w8, [x29, #24]
    add x0, x29, #24
    adrp x1, throw_info
    add x1, x1, :lo12:throw_info
    bl _CxxThrowException          // +32, state 1
    brk #1
resume:
    ldr w0, [x29, #16]
    .seh_startepilogue
    ldp x29, x30, [sp], #32
    .seh_save_fplr_x 32
    .seh_endepilogue
    ret
    .seh_handlerdata
    .word function_info@IMGREL
    .text
.seh_endproc

// Combine the typed catch variable at entry SP - 12 with the marker
// from the cleanup action. Return continuation index zero.
.p2align 2
cleanup:
    mov w8, #1
    str w8, [x29, #16]
    ret
catch_int:
    ldp w8, w9, [x29, #16]
    add w8, w8, w9
    str w8, [x29, #16]
    mov w0, #0
    ret

.section .xdata,"dr"
.p2align 2
function_info:
    .byte 0x38                   // unwind map, try map, synchronous EH
    .word unwind_map@IMGREL
    .word try_map@IMGREL
    .word ip_map@IMGREL
// Small unsigned FH4 fields occupy a single byte with the low bit clear.
unwind_map:
    .byte 6, 8, 14               // 0 -> -1, 1 -> 0 with cleanup funclet
    .word cleanup@IMGREL
    .byte 56                     // 2 -> -1 (seven bytes back)
try_map:
    .byte 2, 0, 2, 4             // one try: low=0, high=1, catchHigh=2
    .word handlers@IMGREL
handlers:
    .byte 2, 0x1e                // one typed catch, one image-relative continuation
    .word int_type@IMGREL
    .byte 15
    .word -12
    .word catch_int@IMGREL
    .word resume@IMGREL
ip_map:
    .byte 6, 0, 0, 64, 4, 8, 0  // +0 -> -1, +32 -> 1, +36 -> -1

.p2align 2
throw_info:
    .word 0, 0, 0
    .word types@IMGREL
types:
    .word 1
    .word catchable@IMGREL
catchable:
    .word 1
    .word int_type@IMGREL
    .word 0, -1, 0, 4, 0

.data
.p2align 3
int_type:
    .xword "??_7type_info@@6B@"
    .xword 0
    .asciz ".H"
