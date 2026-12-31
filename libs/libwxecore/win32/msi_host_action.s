# SPDX-License-Identifier: MIT
# Import descriptor for the sibling Action.dll with no imported names, so the
# loader maps the action DLL as a normal dependency of the MSI host. An
# import library with an empty EXPORTS list cannot express this: lld-link 18
# rejects it (".idata$4 should not refer to special section 0"). NASM's win32
# format has no image-relative relocations, so this part is assembled by clang.
	.section .idata$2,"dr"
	.p2align 2
	.rva action_ilt
	.long 0, 0
	.rva action_name
	.rva action_iat
	.section .idata$4,"dr"
	.p2align 3
action_ilt:
	.long 0
	.if WIDE
	.long 0
	.endif
	.section .idata$5,"dr"
	.p2align 3
action_iat:
	.long 0
	.if WIDE
	.long 0
	.endif
	.section .idata$7,"dr"
action_name:
	.asciz "Action.dll"
