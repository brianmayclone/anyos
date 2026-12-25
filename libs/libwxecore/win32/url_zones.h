// SPDX-License-Identifier: MIT
#ifndef WXE_URL_ZONES_H
#define WXE_URL_ZONES_H
#include <stdint.h>
// Whether an activation asks for the class InternetSecurityManager.
int wxe_zones_class(const void *id);
uint32_t wxe_zones_factory(const void *iid, void **out);
#endif
