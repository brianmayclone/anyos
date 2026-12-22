/* SPDX-License-Identifier: MIT
 * Holds the device file of module_live.c, then only a mapping of it. */
#include "linux_program.h"

__attribute__((force_align_arg_pointer)) void _start(void)
{
	int fd = open_device("/dev/live");
	long p = OK("map", map_file(4096, PROT_READ, fd, 0));
	sleep_ms(3000);
	OK("close", SYS(close, fd, 0, 0));
	sleep_ms(3000);
	check("value", *(volatile int *)p, *(volatile int *)p == 42);
	finish();
}
