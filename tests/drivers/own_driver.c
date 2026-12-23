/* SPDX-License-Identifier: MIT
 * Drivers that somebody could build and install, good and bad ones. */
#include "anyos_module.h"

/* No address of a processor, so the access always fails. The first megabytes
 * are mapped in the kernel, a null pointer would not do. */
#define NOWHERE (*(volatile int *)0xdead000000000000)
enum { GOOD, CRASHES, HANGS, CRASHES_LATER, FAILS, HOLDS };

static void later(void *arg)
{
	(void)arg;
	ak_sleep_us(10000000);
	NOWHERE = 1;
}
/* There are two training devices, and the holder has one of them. */
static int training(const struct ak_pci *card)
{
	return card->vendor == 0x1234 && card->device == 0x11e8;
}
static const char *look(struct ak_pci *mine)
{
	struct ak_pci card;
	unsigned used = 0, found = 0;
	for (unsigned i = 0; ak_pci_at(i, &card); i++) {
		unsigned class = card.class_code >> 8;
		/* Disks, displays, USB and SMBus. */
		used += class >> 8 == 1 || class >> 8 == 3 || class == 0xc03 || class == 0xc05;
		if (training(&card)) {
			found++;
			*mine = card;
		}
	}
	return used || found > 1 ? "sees devices in use" : found ? "sees only its device" : "misses its device";
}
static void again(void *arg)
{
	struct ak_pci card;
	(void)arg;
	ak_sleep_us(200000);
	ak_log(look(&card));
	ak_log("looked from a thread");
}
/* Comes with anyOS, needs a while and registers its device nowhere. */
static int hold(void)
{
	struct ak_pci card, last = { 0 };
	ak_sleep_us(500000);
	for (unsigned i = 0; ak_pci_at(i, &card); i++)
		if (training(&card))
			last = card;
	ak_pci_bars(&last);
	ak_log("holds a device");
	return 0;
}
int anyos_module_init(void)
{
	struct ak_pci card = { 0 };
	if (FAULT == HOLDS)
		return hold();
	ak_log(look(&card));
	/* It stays visible after it was set up. */
	ak_pci_bars(&card);
	if (FAULT == GOOD)
		ak_thread(again, 0);
	if (FAULT == CRASHES)
		NOWHERE = 1;
	while (FAULT == HANGS)
		ak_sleep_us(100000);
	if (FAULT == CRASHES_LATER)
		ak_thread(later, 0);
	return FAULT == FAILS ? -5 : 0;
}
int anyos_module_exit(void) { return 0; }
