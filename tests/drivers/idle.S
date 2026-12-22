/* SPDX-License-Identifier: MIT
 * Stands in for the text console so that the kernel keeps running. With
 * BRIGHTNESS it asks for this percentage every second. */
	.globl _start
_start:	movl $8, %eax		/* SYS_SLEEP */
	movl $1000, %ebx	/* milliseconds */
	syscall
#ifdef BRIGHTNESS
	movl $726, %eax		/* SYS_POWER */
	movl $1, %ebx		/* set the brightness */
	movl $BRIGHTNESS, %r10d
	syscall
#endif
	jmp _start
