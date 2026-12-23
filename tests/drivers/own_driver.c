/* SPDX-License-Identifier: MIT
 * Drivers that somebody could build and install, good and bad ones. */
#include "anyos_module.h"

/* No address of a processor, so the access always fails. The first megabytes
 * are mapped in the kernel, a null pointer would not do. */
#define NOWHERE (*(volatile int *)0xdead000000000000)
enum { GOOD, CRASHES, HANGS, CRASHES_LATER, FAILS };

static void later(void *arg)
{
	(void)arg;
	ak_sleep_us(10000000);
	NOWHERE = 1;
}
int anyos_module_init(void)
{
	struct ak_pci card;
	unsigned disks = 0, screens = 0, training = 0;
	for (unsigned i = 0; ak_pci_at(i, &card); i++) {
		disks += card.class_code >> 16 == 1;
		screens += card.class_code >> 16 == 3;
		training += card.vendor == 0x1234 && card.device == 0x11e8;
	}
	ak_log(disks || screens ? "sees devices in use" : training == 1 ? "sees only its device" : "misses its device");
	if (FAULT == CRASHES)
		NOWHERE = 1;
	while (FAULT == HANGS)
		ak_sleep_us(100000);
	if (FAULT == CRASHES_LATER)
		ak_thread(later, 0);
	return FAULT == FAILS ? -5 : 0;
}
int anyos_module_exit(void) { return 0; }
