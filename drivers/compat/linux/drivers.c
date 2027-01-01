/* SPDX-License-Identifier: MIT
 * Drivers compiled into this build. */
#include "device.h"

#define DRIVERS(X) \
	X(rtw89_8922ae_driver, "RTL8922AE") \
	X(rtw89_8852be_driver, "RTL8852BE") \
	X(rtw89_8852ce_driver, "RTL8852CE") \
	X(rtw89_8852ae_driver, "RTL8852AE") \
	X(rtw89_8852bte_driver, "RTL8852BTE") \
	X(rtw89_8851be_driver, "RTL8851BE") \
	X(rtw_8723de_driver, "RTL8723DE") \
	X(rtw_8821ce_driver, "RTL8821CE") \
	X(rtw_8822be_driver, "RTL8822BE") \
	X(rtw_8822ce_driver, "RTL8822CE")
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
