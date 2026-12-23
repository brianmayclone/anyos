/* SPDX-License-Identifier: MIT
 * Stands in for the text console and loads and unloads the variants of
 * module_live.c. Results go to the kernel log as names of missing programs. */
#include <stddef.h>
#include <stdint.h>

enum { SPAWN = 710, SLEEP = 8, VERBOSE = 283, DEVIOCTL = 21, LOAD = 0x714, UNLOAD, STATUS };

static long call(long n, long a, long b, long c)
{
	register long r10 __asm__("r10") = b;
	__asm__ volatile("push %%rbx; mov %1, %%rbx; syscall; pop %%rbx" : "+a"(n) : "r"(a), "r"(r10), "d"(c)
	    : "rcx", "r11", "memory");
	return (int)n;
}
static size_t length(const char *s)
{
	size_t n = 0;
	while (s[n])
		n++;
	return n;
}
static int same(const char *a, const char *b)
{
	while (*b && *a == *b)
		a++, b++;
	return !*b;
}
static char text[256];
static int module(int what, const char *name)
{
	struct { uint32_t name_bytes, room; const char *name; char *text; } request = {
		length(name), sizeof text - 1, name, text };
	int n = call(DEVIOCTL, 9, what, (long)&request);
	if (what == STATUS)
		text[n > 0 ? n : 0] = 0;
	return n;
}
#ifdef CLOSED
#define EXPECT_CLOSED 1
#else
#define EXPECT_CLOSED 0
#endif

/* The kernel logs programs that it cannot start. */
static int failed;
static void say(const char *what, const char *name)
{
	static char line[400] = "/LIVE-";
	char *p = line + 6;
	const char *parts[] = {what, "-", name, "-", text};
	for (int i = 0; i < 5; i++) {
		for (const char *s = parts[i]; *s; s++)
			*p++ = *s == '\n' || *s == ' ' ? '_' : *s;
	}
	*p = 0;
	call(SPAWN, (long)line, (long)line, 0);
}
static void check(int good, const char *what, const char *name)
{
	if (!good) {
		failed = 1;
		say("WRONG", what);
		say("WRONG", name);
	}
}
static void until(const char *name, const char *state)
{
	for (int i = 0; i < 500; i++) {
		module(STATUS, name);
		if (same(text, state))
			return;
		call(SLEEP, 10, 0, 0);
	}
	check(0, state, name);
}
static void defective(const char *name, const char *state)
{
	check(!module(LOAD, name), "load", name);
	until(name, "running");
	check(!module(UNLOAD, name), "unload", name);
	until(name, state);
	check(module(UNLOAD, name) == -16 && module(LOAD, name) == -17, "locked", name);
}

/* A program holds a file, then only a mapping of it. */
static void program(const char *name)
{
	check(!module(LOAD, name), "load", name);
	until(name, "running");
	call(SPAWN, (long)"/System/bin/client", (long)"/System/bin/client", 0);
	call(SLEEP, 1500, 0, 0);
	check(module(UNLOAD, name) == -16, "open file", name);
	call(SLEEP, 3000, 0, 0);
	check(module(UNLOAD, name) == -16, "mapping", name);
	until(name, "running");
	call(SLEEP, 3000, 0, 0);
	check(!module(UNLOAD, name), "after the program", name);
	until(name, "unloaded");
	check(!text[9], "leaks", text);
}

void _start(void)
{
	call(VERBOSE, 1, 0, 0);
	if (EXPECT_CLOSED) {
		check(module(LOAD, "live") == -38 && module(UNLOAD, "live") == -38 && !module(STATUS, "live"), "closed", "live");
		goto end;
	}
	check(module(LOAD, "../live") == -22 && module(LOAD, "") < 0, "names", "");
	check(module(LOAD, "missing") == -2 && module(UNLOAD, "missing") == -2, "missing", "");
	check(module(LOAD, "other-kernel") == -22, "other-kernel", "");
	until("other-kernel", "rejected\nwas built for kernel 0123");
	check(module(LOAD, "unnamed") == -22, "unnamed", "");
	until("unnamed", "rejected\nthe driver does not name");

	for (int i = 0; i < 30; i++) {
		check(!module(LOAD, "live"), "load", "live");
		until("live", "running\n");
		check(module(LOAD, "live") == -17, "twice", "live");
		call(SLEEP, 20, 0, 0);
		check(!module(UNLOAD, "live"), "unload", "live");
		until("live", "unloaded\n");
		check(!text[9], "leaks", text);
	}
	say("ROUNDS", "");

	program("live");
	program("heap-table");
	say("FILES", "");

	check(!module(LOAD, "keeps-memory"), "load", "keeps-memory");
	until("keeps-memory", "running");
	module(UNLOAD, "keeps-memory");
	until("keeps-memory", "unloaded\nnot released: 2 memory blocks");
	check(!module(LOAD, "bad-init"), "load", "bad-init");
	until("bad-init", "failed\nanyos_module_init returned -7");
	check(!module(UNLOAD, "bad-init"), "unload", "bad-init");
	until("bad-init", "unloaded");
	defective("keeps-irq", "defective\nstill in use: 1 interrupts");
	defective("keeps-thread", "defective\nstill in use: 1 threads");
	defective("keeps-dma", "defective\nstill in use: 1 devices with DMA");
	defective("bad-exit", "defective\nanyos_module_exit returned -3");
	/* The others are not disturbed by those that stay. */
	check(!module(LOAD, "live"), "load", "live");
	until("live", "running");
	check(!module(UNLOAD, "live"), "unload", "live");
	until("live", "unloaded");
end:
	text[0] = 0;
	say(failed ? "FAIL" : "PASS", "");
	for (;;)
		call(SLEEP, 1000, 0, 0);
}
