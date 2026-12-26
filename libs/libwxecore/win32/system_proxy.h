// SPDX-License-Identifier: MIT
// Proxies and stubs of the interfaces that Windows itself brings, for objects
// in other apartments and processes. An interface supplies the methods of its
// proxy and a function for the other side. Both sides are WXE, so the messages
// have a form of their own.
#pragma once
#include <stddef.h>
#include <stdint.h>
#include "rpc.h"

typedef struct { uint8_t *data; uint32_t pos, size, error; } ProxyStream;
uint8_t *wxe_stream_take(ProxyStream *s, uint32_t n);
void wxe_stream_put(ProxyStream *s, uint32_t v);
uint32_t wxe_stream_get(ProxyStream *s);
// An object that travels as `iid`. Returns why it cannot.
uint32_t wxe_stream_put_object(ProxyStream *s, void *object, const void *iid);

ProxyStream wxe_proxy_begin(void);
// Sends what `out` holds and frees it. The caller ends a successful call.
uint32_t wxe_proxy_transact(void *channel, const void *iid, uint32_t method, ProxyStream *out, RPC_MESSAGE *m,
                            ProxyStream *in);
void wxe_proxy_end(void *channel, RPC_MESSAGE *m);
// The other side: the answer to `m`, unless one of the streams has an error.
uint32_t wxe_proxy_answer(void *channel, RPC_MESSAGE *m, const void *iid, const ProxyStream *in, ProxyStream *out);

typedef struct SystemProxy {
    const void *vt;
    const void *buffer; // IRpcProxyBuffer
    uint32_t refs;
    void *outer, *channel;
    uint8_t iid[16];
} SystemProxy;
// The first three methods of every proxy.
uint32_t __stdcall wxe_proxy_query(SystemProxy *p, const void *iid, void **out);
uint32_t __stdcall wxe_proxy_add(SystemProxy *p);
uint32_t __stdcall wxe_proxy_release(SystemProxy *p);
// The channel for one call, or NULL. A reentrant Disconnect may drop it.
void *wxe_proxy_channel(SystemProxy *p);
void wxe_proxy_channel_done(void *channel);

typedef struct {
    uint8_t iid[16], class[16];
    const void *const *methods;
    uint32_t (*serve)(void *server, void *channel, void *message, const void *iid);
} SystemInterface;
// VARIANT and BSTR in a message, for the proxies of Automation. A value read
// goes into empty memory, NULL and an empty text stay apart.
void wxe_dispatch_put_value(ProxyStream *s, void *variant);
void wxe_dispatch_get_value(ProxyStream *s, void *variant);
void wxe_dispatch_put_text(ProxyStream *s, uint16_t *text);
uint16_t *wxe_dispatch_get_text(ProxyStream *s);
// The interface as its type library describes it, or NULL: typelib_proxy.c
const SystemInterface *wxe_typelib_interface(const void *iid);

extern const SystemInterface wxe_dispatch_interface, wxe_service_provider_interface, wxe_persist_interface;

// The class of the proxies for an interface. Returns 0 without one.
int wxe_system_proxy_class(const void *iid, void *class);
// The IPSFactoryBuffer of such a class, which needs no release, or NULL.
void *wxe_system_proxy_factory(const void *class);
