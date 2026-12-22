/* SPDX-License-Identifier: MIT
 * The little a Linux test program needs when it runs without a C library. */
#pragma once
#include <asm/stat.h>
#include <asm/unistd.h>
#include <linux/fcntl.h>
#include <linux/mman.h>
#include <linux/poll.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __i386__
/* The sixth argument takes the register that addresses the stack. */
__asm__("call32: push %ebp; push %ebx; push %esi; push %edi; mov 20(%esp), %eax; mov 24(%esp), %ebx;"
    "mov 28(%esp), %ecx; mov 32(%esp), %edx; mov 36(%esp), %esi; mov 40(%esp), %edi; mov 44(%esp), %ebp;"
    "int $0x80; pop %edi; pop %esi; pop %ebx; pop %ebp; ret");
long call(long n, long a, long b, long c, long d, long e, long f) __asm__("call32");
#define __NR_FILE_STATUS __NR_stat64
#define stat stat64
#else
#define __NR_FILE_STATUS __NR_stat
static long call(long n, long a, long b, long c, long d, long e, long f)
{
	register long r10 __asm__("r10") = d, r8 __asm__("r8") = e, r9 __asm__("r9") = f;
	__asm__ volatile("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9)
	    : "rcx", "r11", "memory");
	return n;
}
#endif
#define SYS(name, a, b, c) call(__NR_##name, (long)(a), (long)(b), (long)(c), 0, 0, 0)
void *memset(void *p, int c, size_t n)
{
	for (size_t i = 0; i < n; i++)
		((volatile char *)p)[i] = c;
	return p;
}

void *memcpy(void *to, const void *from, size_t n)
{
	for (size_t i = 0; i < n; i++)
		((volatile char *)to)[i] = ((const char *)from)[i];
	return to;
}

/* Addresses of 32-bit programs may look negative. */
#define FAILED(address) ((unsigned long)(address) > -4096ul)
static inline long map_file(size_t bytes, int access, int fd, uint64_t offset)
{
#ifdef __i386__
	return call(__NR_mmap2, 0, bytes, access, MAP_SHARED, fd, offset >> 12);
#else
	return call(__NR_mmap, 0, bytes, access, MAP_SHARED, fd, offset);
#endif
}

static inline long map_memory(void *at, size_t bytes)
{
	int flags = MAP_PRIVATE | MAP_ANONYMOUS | (at != NULL ? MAP_FIXED : 0);
#ifdef __i386__
	return call(__NR_mmap2, (long)at, bytes, PROT_READ | PROT_WRITE, flags, -1, 0);
#else
	return call(__NR_mmap, (long)at, bytes, PROT_READ | PROT_WRITE, flags, -1, 0);
#endif
}

static int failures;
static void say(const char *text, long value)
{
	char line[160] = "CLIENT ", *p = line + 7;
	while (*text)
		*p++ = *text++;
	*p++ = ' ';
	unsigned long v = value;
	if (value < 0) {
		*p++ = '-';
		v = -v;
	}
	char digits[20];
	int n = 0;
	do
		digits[n++] = '0' + v % 10;
	while (v /= 10);
	while (n)
		*p++ = digits[--n];
	*p++ = '\n';
	SYS(write, 1, line, p - line);
}
static long check(const char *text, long value, int good)
{
	if (!good) {
		failures++;
		say("WRONG:", failures);
	}
	say(text, value);
	return value;
}
#define OK(text, value) ({ long v_ = (value); check(text, v_, v_ >= 0); })

static inline void sleep_ms(long ms)
{
	struct { long s, ns; } pause = {ms / 1000, ms % 1000 * 1000000};
	SYS(nanosleep, &pause, 0, 0);
}
/* Device files appear when their module is ready. */
static inline int open_device(const char *path)
{
	int fd = -1;
	for (int i = 0; i < 200 && fd < 0; i++) {
		if (i)
			sleep_ms(200);
		fd = SYS(open, path, O_RDWR | O_CLOEXEC, 0);
	}
	return OK("open", fd);
}
static inline _Noreturn void finish(void)
{
	say(failures ? "FAIL" : "PASS", failures);
	SYS(exit_group, failures != 0, 0, 0);
	__builtin_unreachable();
}
