// SPDX-License-Identifier: MIT
// IServiceProvider between apartments and processes: the service comes back
// as the interface that the caller asked for.
#include "dispatcher.h"
#include "system_proxy.h"

#define API __stdcall
u32 wxe_com_unpack(const uint8_t *data, void **object);
enum { BAD_DATA = 0x800706f7u, BAD_POINTER = 0x80004003u, GONE = 0x80010108u, QUERY_SERVICE = 3 };
typedef struct Provider {
    const struct {
        u32 (API *query)(void *, const void *, void **);
        u32 (API *add)(void *);
        u32 (API *release)(void *);
        u32 (API *service)(void *, const void *, const void *, void **);
    } *vt;
} Provider;

static u32 API query_service(SystemProxy *p, const void *service, const void *iid, void **out) {
    if (!out) return BAD_POINTER;
    *out = NULL;
    if (!service || !iid) return BAD_POINTER;
    void *channel = wxe_proxy_channel(p);
    if (!channel) return GONE;
    RPC_MESSAGE m;
    ProxyStream request = wxe_proxy_begin(), answer;
    uint8_t *ids = wxe_stream_take(&request, 32);
    if (ids) {
        __builtin_memcpy(ids, service, 16);
        __builtin_memcpy(ids + 16, iid, 16);
    }
    u32 hr = wxe_proxy_transact(channel, p->iid, QUERY_SERVICE, &request, &m, &answer);
    if (!hr) {
        hr = wxe_stream_get(&answer);
        if (wxe_stream_get(&answer)) {
            const uint8_t *object = wxe_stream_take(&answer, WXE_COM_REFERENCE);
            if (object) answer.error = wxe_com_unpack(object, out);
        }
        if (answer.error) hr = answer.error;
        wxe_proxy_end(channel, &m);
    }
    wxe_proxy_channel_done(channel);
    return hr;
}

static u32 serve(void *server, void *channel, void *message, const void *iid) {
    RPC_MESSAGE *m = message;
    Provider *provider = server;
    if (m->DataRepresentation != 0x10 || (m->ProcNum & 0x7fff) != QUERY_SERVICE) return BAD_DATA;
    ProxyStream in = {m->Buffer, 0, m->BufferLength, 0}, out = wxe_proxy_begin();
    const uint8_t *ids = wxe_stream_take(&in, 32);
    if (ids && !out.error) {
        uint8_t wanted[32] __attribute__((aligned(8)));
        __builtin_memcpy(wanted, ids, sizeof wanted);
        Provider *found = NULL;
        u32 hr = provider->vt->service(provider, wanted, wanted + 16, (void **)&found);
        const int given = !(hr >> 31) && found;
        wxe_stream_put(&out, hr);
        wxe_stream_put(&out, (u32)given);
        if (given) {
            hr = wxe_stream_put_object(&out, found, wanted + 16);
            if (hr) { // it cannot leave its apartment as this interface
                out.pos = 0;
                wxe_stream_put(&out, hr);
                wxe_stream_put(&out, 0);
            }
            found->vt->release(found);
        }
    }
    return wxe_proxy_answer(channel, m, iid, &in, &out);
}

static const void *const methods[] = {wxe_proxy_query, wxe_proxy_add, wxe_proxy_release, query_service};
const SystemInterface wxe_service_provider_interface = {
    {0xc1, 0x40, 0x51, 0x6d, 0x36, 0x74, 0xce, 0x11, 0x80, 0x34, 0, 0xaa, 0, 0x60, 9, 0xfa},
    {0x10, 0x63, 0xda, 0xb8, 0x9b, 0xe1, 0xd0, 0x11, 0x93, 0x3c, 0, 0xa0, 0xc9, 0x0d, 0xca, 0xa9}, // of actxprxy.dll
    methods, serve};
