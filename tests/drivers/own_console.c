/* SPDX-License-Identifier: MIT
 * Stands in for the text console. Line N of /plan says what to do after start
 * N, see own_boot.py. Results go to the kernel log as names of missing
 * programs. The same source is driverctl, the only program that may change
 * drivers. It finds the word of the plan in /job. */
#include <stddef.h>
#include <stdint.h>

enum { ADMIN = 1000, DENIED = -13 };
enum { EXIT = 1, WAITPID = 12, SPAWN_PROGRAM = 27, GETUID = 221, SET_IDENTITY = 233, WRITE = 2, READ, OPEN, CLOSE, SLEEP = 8, DEVIOCTL = 21, SPAWN = 710, AUTHENTICATE = 223, CHMOD, SHUTDOWN = 282,
       VERBOSE = 283, INSTALL = 0x717, REMOVE, LIST, PRINTED };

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
static char *add(char *to, const char *text)
{
	while (*text)
		*to++ = *text++;
	*to = 0;
	return to;
}
static void say(const char *what, const char *text)
{
	static char line[600];
	char *end = add(add(add(line, "/OWN-"), what), "-");
	for (; *text && end < line + sizeof line - 2; text++)
		*end++ = *text == ' ' || *text == '\t' || *text == '\n' ? '_' : *text;
	*end = 0;
	call(SPAWN, (long)line, (long)line, 0);
}
static size_t load(const char *path, char *to, size_t room)
{
	size_t n = 0;
	int fd = call(OPEN, (long)path, 0, 0), got;
	if (fd < 0)
		return 0;
	while (n < room && (got = call(READ, fd, (long)to + n, room - n)) > 0)
		n += got;
	call(CLOSE, fd, 0, 0);
	return n;
}

static char file[1 << 20], plan[1024], reply[1024];
static int own(int what, const char *name, size_t bytes)
{
	struct { uint32_t name_bytes, file_bytes, room, unused; const char *name; char *file, *reply; } request = {
		length(name), bytes, sizeof reply - 1, 0, name, file, reply };
	for (size_t i = 0; i < sizeof reply; i++)
		reply[i] = 0;
	return call(DEVIOCTL, 9, what, (long)&request);
}

static int install(const char *name)
{
	static char path[100];
	add(add(add(path, "/mods/"), name), ".mod");
	return own(INSTALL, name, load(path, file, sizeof file));
}
#ifdef DRIVERCTL
static void change(char *word)
{
	char *name = word + 1;
	int code;
	switch (word[0]) {
	case 'i':
		code = install(name);
		say(code ? "refused" : "installed", code == DENIED ? "nobody allowed it" : code ? reply : name);
		break;
	case 'r':
		code = own(REMOVE, name, 0);
		say(code == DENIED ? "kept" : code ? "missing" : "removed", name);
	}
}
void _start(void)
{
	load("/job", plan, sizeof plan - 1);
	change(plan);
	call(EXIT, 0, 0, 0);
	__builtin_unreachable();
}
#else
static void ask(const char *word, int as_admin)
{
	int fd = call(OPEN, (long)"/job", 1 | 4 | 8, 0), code = 0;
	call(WRITE, fd, (long)word, length(word) + 1);
	call(CLOSE, fd, 0, 0);
	if (as_admin)
		call(SET_IDENTITY, ADMIN, 0, 0);
	int tid = call(SPAWN_PROGRAM, (long)"/System/bin/driverctl", 0, (long)"driverctl");
	call(WAITPID, tid, (long)&code, 0);
}

static void run(char *word)
{
	char *name = word + 1;
	int code = 0;
	switch (word[0]) {
	case 'i':
	case 'r': ask(word, 0); break;
	/* The rest of the plan runs as an administrator, but nobody confirms. */
	case 'u': ask(name, call(GETUID, 0, 0, 0) == 0); break;
	case 'x': say(install(name) == DENIED ? "stranger-refused" : "stranger-installed", name); break;
	case 'l': own(LIST, "", 0); say("list", reply); break;
	case 'p': own(PRINTED, name, 0); say("printed", reply); break;
	case 'a': say(call(AUTHENTICATE, (long)"root", (long)"", 0) ? "stranger" : "signed-in", ""); break;
	case 'o': call(CHMOD, (long)"/System/Drivers/dev/list", 0xfff, 0); say("opened", ""); break;
	case 'c': call(CHMOD, (long)"/System/Drivers/dev/list", 0xf00, 0); say("closed", ""); break;
	case 's':
		for (; *name; name++)
			code = code * 10 + *name - '0';
		call(SLEEP, code * 1000, 0, 0);
		break;
	case 'b':
		say("restart", "");
		/* The log goes out in the background, a restart does not wait for it. */
		call(SLEEP, 500, 0, 0);
		call(SHUTDOWN, 1, 0, 0);
	}
}

void _start(void)
{
	char start = '0', *at = plan;
	call(VERBOSE, 1, 0, 0);
	load("/start", &start, 1);
	int fd = call(OPEN, (long)"/start", 1 | 4 | 8, 0);
	start++;
	call(WRITE, fd, (long)&start, 1);
	call(CLOSE, fd, 0, 0);
	load("/plan", plan, sizeof plan - 1);
	for (int skip = start - '1'; skip && *at; at++)
		skip -= *at == '\n';
	while (*at && *at != '\n') {
		char *word = at;
		while (*at && *at != ' ' && *at != '\n')
			at++;
		int last = *at != ' ';
		*at++ = 0;
		run(word);
		if (last)
			break;
	}
	say("DONE", "");
	for (;;)
		call(SLEEP, 1000, 0, 0);
}
#endif
