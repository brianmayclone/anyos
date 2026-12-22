/* SPDX-License-Identifier: MIT
 * Platform policy from ACPI is not connected. The driver then keeps its
 * defaults: no 6 GHz permission and no dynamic transmit power increase. */
#include "linux/wlan.h"
#include "../../third_party/rtw89/acpi.h"

int rtw89_acpi_evaluate_dsm(struct rtw89_dev *rtwdev, enum rtw89_acpi_dsm_func func,
			    struct rtw89_acpi_dsm_result *res)
{
	return -ENOENT;
}
