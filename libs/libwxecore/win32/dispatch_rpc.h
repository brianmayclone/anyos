// SPDX-License-Identifier: MIT
// The proxy and stub of IDispatch that Windows itself brings, for objects in
// other processes. Interfaces derived from IDispatch use the calls as well.
#pragma once
#include <stdint.h>
// The class of the proxies for IDispatch and for dispinterfaces.
#define WXE_DISPATCH_PROXY {0x20, 4, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46}
void *wxe_dispatch_factory(void); // an IPSFactoryBuffer that needs no release
// The four methods over an IRpcChannelBuffer, and their other side. `call`
// takes the arguments of the method behind its this pointer.
uint32_t wxe_dispatch_count(void *channel, const void *iid, uint32_t *n);
uint32_t wxe_dispatch_info(void *channel, const void *iid, uint32_t i, uint32_t lcid, void **out);
uint32_t wxe_dispatch_names(void *channel, const void *iid, const void *reserved, uint16_t **names, uint32_t n,
                            uint32_t lcid, int32_t *ids);
uint32_t wxe_dispatch_invoke(void *channel, const void *iid, int32_t id, const void *reserved, uint32_t lcid,
                             uint32_t flags, void *in, void *result, void *exception, uint32_t *bad);
uint32_t wxe_dispatch_serve(void *server, void *channel, void *message, const void *iid);
