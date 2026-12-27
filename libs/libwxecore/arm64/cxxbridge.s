// SPDX-License-Identifier: MIT
// Keep vcruntime's termination policy outside ntdll. Tail calls preserve
// the language handler's four arguments and the return address at throw.
.text
.macro route name, target
.globl \name
.p2align 2
\name:
    adrp x16, __imp_\target
    ldr x16, [x16, :lo12:__imp_\target]
    br x16
.endm
route __CxxFrameHandler3, WxeCxxFrameHandler3
route __CxxFrameHandler4, WxeCxxFrameHandler4

.globl _CxxThrowException
.p2align 2
_CxxThrowException:
    adrp x2, __std_terminate
    add x2, x2, :lo12:__std_terminate
    adrp x16, __imp_WxeCxxThrowException
    ldr x16, [x16, :lo12:__imp_WxeCxxThrowException]
    br x16
