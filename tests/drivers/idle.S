/* SPDX-License-Identifier: MIT
 * Stands in for the text console so that the kernel keeps running. */
	.globl _start
_start:	movl $8, %eax		/* SYS_SLEEP */
	movl $1000, %ebx	/* milliseconds */
	syscall
	jmp _start
