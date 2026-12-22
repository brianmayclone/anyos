/* SPDX-License-Identifier: MIT
 * Drivers compiled into this build. */
#include "device.h"

#define DRIVERS(X) X(rtw89_8922ae_driver, "RTL8922AE")
#define DECLARE(d, n) struct pci_driver *lx_driver_##d(void);
#define ENTRY(d, n) { lx_driver_##d, n },
DRIVERS(DECLARE)
static const struct { struct pci_driver *(*get)(void); const char *name; } table[] = { DRIVERS(ENTRY) };
struct pci_driver *lx_driver(int i, const char **name)
{
	if (i >= (int)ARRAY_SIZE(table))
		return NULL;
	if (name)
		*name = table[i].name;
	return table[i].get();
}
