/* SPDX-License-Identifier: MIT
 * Runs the lines of /commands one after another and reports how each ended.
 * Words are separated by single spaces, NAME=value before a program is its
 * environment. A line that names a device waits until it exists and keeps it open. A
 * program after "& " goes on running while the next lines follow 3 s later.
 * The others are ended after ten minutes, or after 90 seconds from a line
 * "limit 90" on, so that the next ones run too. After a line "output /file"
 * everything goes into that file, which is written to the disk each time. */
#include "linux_program.h"
#define MAX_WORDS 24

static char text[4096];
static int limit = 600;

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
	long r = OK("started", child) < 0 ? child : 0;
	for (int i = 0; r == 0 && i < limit * 10; i++) {
		r = call(__NR_wait4, child, (long)&status, 1 /* WNOHANG */, 0, 0, 0);
		if (r == 0)
			sleep_ms(100);
	}
	if (r == 0) {
		check("ran out of time, seconds", limit, 0);
		SYS(kill, child, 9, 0);
		/* One that hangs in the driver stays, the others go on. */
		for (int i = 0; r == 0 && i < 50; i++) {
			r = call(__NR_wait4, child, (long)&status, 1, 0, 0, 0);
			sleep_ms(100);
		}
	}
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
			open_device(line); /* stays open, so the card is not given back in between */
		else if (line[0] == 'l' && line[5] == ' ')
			for (limit = 0, line += 6; *line; line++)
				limit = limit * 10 + *line - '0';
		else if (line[0] == 'o' && line[6] == ' ') {
			fd = OK("output", SYS(open, line + 7, O_WRONLY | O_CREAT | O_TRUNC | O_APPEND | O_SYNC, 0644));
			SYS(dup2, fd, 1, 0);
		} else
			run(line);
		SYS(fsync, 1, 0, 0);
	}
	finish();
}
