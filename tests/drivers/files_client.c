/* SPDX-License-Identifier: MIT
 * Uses the device file of module_services.c. Its pages hold 1 or 2. When the
 * module takes one back it writes 3 into it, which nobody may ever see. */
#include "linux_program.h"

enum { FLIP = 1, COUNT = 2, BYTES = 64 << 10, WORDS = BYTES / 4, READERS = 3 };

static int bad(const volatile uint32_t *p, size_t bytes)
{
	for (size_t i = 0; i < bytes / 4; i += 256) {
		uint32_t value = p[i];
		if (value != 1 && value != 2) {
			say("saw", value);
			return 1;
		}
	}
	return 0;
}
static uint32_t *map(int fd, int prot)
{
	long p;
	/* The module has 16 places. Mappings of a reader can still be on their way out. */
	for (int i = 0; (p = call(__NR_mmap, 0, BYTES, prot, MAP_SHARED, fd, 0)) == -12 && i < 1000; i++)
		sleep_ms(1);
	check("map", p < 0 ? p : 0, p > 0);
	return p > 0 ? (uint32_t *)p : NULL;
}
static int child_status(long child)
{
	int status = -1;
	OK("child", SYS(wait4, child, &status, 0));
	return status;
}

__attribute__((force_align_arg_pointer)) void _start(void)
{
	int fd = open_device("/dev/modtest");
	uint32_t *p = map(fd, PROT_READ | PROT_WRITE);
	if (p == NULL)
		finish();
	check("first value", p[WORDS - 1], p[WORDS - 1] == 1);
	OK("flip", SYS(ioctl, fd, FLIP, 0));
	check("second value", p[WORDS - 1], p[WORDS - 1] == 2);
	long r = SYS(ioctl, fd, 99, 0);
	check("unknown request", r, r == -25);
	r = call(__NR_mmap, 0, 4096, PROT_READ, MAP_SHARED, fd, 1 << 20);
	check("map outside", r, r == -22);
	r = call(__NR_mmap, 0, 4096, PROT_READ, MAP_PRIVATE, fd, 0);
	check("private mapping", r, r < 0 && r > -4096);

	/* Other processes read and map while the pages are taken back. */
	long readers[READERS];
	for (int n = 0; n < READERS; n++) {
		readers[n] = SYS(fork, 0, 0, 0);
		if (readers[n] == 0) {
			struct { long s, ns; } start, now;
			SYS(clock_gettime, 1, &start, 0);
			int wrong = 0, rounds = n;
			do {
				for (int i = 0; i < 20; i++)
					wrong += bad(p, BYTES);
				if (n == 0) {
					long q = call(__NR_mmap, 0, BYTES, PROT_READ, MAP_SHARED, fd, 0);
					if (q == -12) { /* earlier mappings are still on their way out */
						sleep_ms(1);
					} else {
						wrong += q < 0 || bad((uint32_t *)q, BYTES);
						SYS(munmap, q, BYTES, 0);
						rounds++;
					}
				}
				SYS(clock_gettime, 1, &now, 0);
			} while (wrong == 0 && now.s - start.s < 3);
			SYS(exit_group, wrong != 0 || (n == 0 && rounds < 100), 0, 0);
		}
	}
	int wrong = 0;
	for (int i = 0; i < 3000; i++)
		wrong += SYS(ioctl, fd, FLIP, 0) != 0 || bad(p, BYTES);
	check("wrong after 3000 flips", wrong, wrong == 0);
	for (int n = 0; n < READERS; n++) {
		int status = child_status(readers[n]);
		check("reader", status, status == 0);
	}

	/* A hole in the middle leaves both ends usable. */
	OK("unmap the middle", SYS(munmap, (char *)p + 16384, 16384, 0));
	OK("flip", SYS(ioctl, fd, FLIP, 0));
	check("ends", 0, !bad(p, 16384) && !bad(p + 8192, 32768));

	/* Reading only stays reading only, touched or not. */
	volatile int *step = (int *)call(__NR_mmap, 0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	for (int touched = 0; touched < 2; touched++) {
		uint32_t *q = map(fd, PROT_READ);
		if (q == NULL)
			finish();
		if (touched)
			check("read", *q, !bad(q, 4));
		*step = 0;
		if (SYS(fork, 0, 0, 0) == 0) {
			SYS(mprotect, q, BYTES, PROT_READ | PROT_WRITE);
			*step = 1;
			*(volatile uint32_t *)q = 7;
			*step = 2;
			SYS(exit_group, 0, 0, 0);
		}
		for (int i = 0; i < 40 && *step == 0; i++)
			sleep_ms(50);
		sleep_ms(200);
		check("writing kills", *step, *step == 1);
		check("unchanged", *q, !bad(q, 4));
		OK("unmap", SYS(munmap, q, BYTES, 0));
	}

	OK("unmap", SYS(munmap, p, BYTES, 0));
	int other = OK("duplicate", SYS(dup, fd, 0, 0));
	OK("close", SYS(close, fd, 0, 0));
	for (int i = 0; i < 20 && (r = SYS(ioctl, other, COUNT, 0)) != 1; i++)
		sleep_ms(50);
	check("one file, no mapping left", r, r == 1);
	finish();
}
