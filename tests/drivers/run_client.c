/* SPDX-License-Identifier: MIT
 * Runs the lines of /commands one after another and reports how each ended.
 * Words are separated by single spaces, NAME=value before a program is its
 * environment. A line that names a device waits until it exists. A
 * program after "& " goes on running while the next lines follow 3 s later. */
#include "linux_program.h"
#define MAX_WORDS 24

static char text[4096];

static void run(char *line)
{
	char *words[MAX_WORDS + 1], *env[MAX_WORDS + 1];
	int n = 0, e = 0, stays = line[0] == '&' && line[1] == ' ';
	say(line, 0);
	if (stays)
		line += 2;
	for (char *p = line; *p;) {
		char *word = p;
		int assigned = 0;
		for (; *p && *p != ' '; p++)
			assigned |= *p == '=';
		if (*p)
			*p++ = 0;
		if (n == 0 && assigned && e < MAX_WORDS)
			env[e++] = word;
		else if (n < MAX_WORDS)
			words[n++] = word;
	}
	words[n] = env[e] = 0;
	if (n == 0)
		return;
	long child = SYS(fork, 0, 0, 0);
	if (child == 0) {
		SYS(dup2, 1, 2, 0);
		long r = SYS(execve, words[0], words, env);
		say("cannot start", r);
		SYS(exit_group, 127, 0, 0);
	}
	if (stays) {
		OK("started", child);
		sleep_ms(3000);
		return;
	}
	int status = -1;
	long r = OK("started", child) < 0 ? child : call(__NR_wait4, child, (long)&status, 0, 0, 0, 0);
	check("ended with status", r == child ? status : r, r == child && status == 0);
}

void _start(void)
{
	int fd = OK("commands", SYS(open, "/commands", O_RDONLY, 0));
	long n = SYS(read, fd, text, sizeof(text) - 1);
	SYS(close, fd, 0, 0);
	for (char *p = text; n > 0 && p < text + n;) {
		char *line = p;
		while (p < text + n && *p != '\n')
			p++;
		*p++ = 0;
		if (line[0] == '/' && line[1] == 'd' && line[2] == 'e' && line[3] == 'v' && line[4] == '/')
			SYS(close, open_device(line), 0, 0);
		else
			run(line);
	}
	finish();
}
