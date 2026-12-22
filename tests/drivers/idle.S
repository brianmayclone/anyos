/* SPDX-License-Identifier: MIT
 * Stands in for the text console so that the kernel keeps running. With
 * BRIGHTNESS it asks for this percentage every second, with LINUX it starts
 * the Linux program /System/bin/client first. */
	.globl _start
_start:
#ifdef LINUX
	movl $283, %eax		/* SYS_SET_SERIAL_VERBOSE, for its output */
	movl $1, %ebx
	syscall
	movl $710, %eax		/* SYS_LXE_SPAWN */
	movl $client, %ebx
	movl $client, %r10d
	syscall
#endif
1:	movl $8, %eax		/* SYS_SLEEP */
	movl $1000, %ebx	/* milliseconds */
	syscall
#ifdef BRIGHTNESS
	movl $726, %eax		/* SYS_POWER */
	movl $1, %ebx		/* set the brightness */
	movl $BRIGHTNESS, %r10d
	syscall
#endif
	jmp 1b
#ifdef LINUX
client:	.asciz "/System/bin/client"
#endif
