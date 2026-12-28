/* SPDX-License-Identifier: MIT
 * Stands in for the text console so that the kernel keeps running. With
 * BRIGHTNESS it asks for this percentage every second, with LINUX it starts
 * the Linux program /System/bin/client first, whose output goes to the serial
 * port unless QUIET is set. With SLEEP it suspends the
 * computer after this number of seconds and starts the program again. The
 * brightness is left alone from then on. */
	.globl _start
_start:
#ifdef SLEEP
	movl $SLEEP, %r12d
#endif
#ifdef LINUX
#ifndef QUIET
	movl $283, %eax		/* SYS_SET_SERIAL_VERBOSE, for its output */
	movl $1, %ebx
	syscall
#endif
2:	movl $710, %eax		/* SYS_LXE_SPAWN */
	movl $client, %ebx
	movl $client, %r10d
	syscall
#endif
1:	movl $8, %eax		/* SYS_SLEEP */
	movl $1000, %ebx	/* milliseconds */
	syscall
#ifdef SLEEP
	decl %r12d
	js 1b
	jnz 3f
	movl $726, %eax		/* SYS_POWER */
	movl $3, %ebx		/* sleep */
	syscall
	movl $8, %eax
	movl $3000, %ebx
	syscall
	jmp 2b
3:
#endif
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
