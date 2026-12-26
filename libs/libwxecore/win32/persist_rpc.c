// SPDX-License-Identifier: MIT
// IPersist between apartments and processes: the class of an object.
#include "dispatcher.h"
#include "system_proxy.h"

#define API __stdcall
enum { BAD_DATA = 0x800706f7u, BAD_POINTER = 0x80004003u, GONE = 0x80010108u, GET_CLASS_ID = 3 };
typedef struct Persist {
    const struct {
        void *unknown[3];
        u32 (API *class_id)(struct Persist *, void *);
    } *vt;
} Persist;

static u32 API get_class_id(SystemProxy *p, void *out) {
    if (!out) return BAD_POINTER;
    void *channel = wxe_proxy_channel(p);
    if (!channel) return GONE;
    RPC_MESSAGE m;
    ProxyStream request = wxe_proxy_begin(), answer;
    u32 hr = wxe_proxy_transact(channel, p->iid, GET_CLASS_ID, &request, &m, &answer);
    if (!hr) {
        hr = wxe_stream_get(&answer);
        const uint8_t *id = wxe_stream_take(&answer, 16);
        if (id) __builtin_memcpy(out, id, 16);
        else hr = answer.error;
        wxe_proxy_end(channel, &m);
    }
    wxe_proxy_channel_done(channel);
    return hr;
}
static u32 serve(void *server, void *channel, void *message, const void *iid) {
    RPC_MESSAGE *m = message;
    Persist *object = server;
    if (m->DataRepresentation != 0x10 || (m->ProcNum & 0x7fff) != GET_CLASS_ID) return BAD_DATA;
    ProxyStream in = {m->Buffer, 0, m->BufferLength, 0}, out = wxe_proxy_begin();
    if (!out.error) {
        uint8_t id[16] __attribute__((aligned(8))) = {0};
        wxe_stream_put(&out, object->vt->class_id(object, id));
        uint8_t *to = wxe_stream_take(&out, sizeof id);
        if (to) __builtin_memcpy(to, id, sizeof id);
    }
    return wxe_proxy_answer(channel, m, iid, &in, &out);
}

static const void *const methods[] = {wxe_proxy_query, wxe_proxy_add, wxe_proxy_release, get_class_id};
const SystemInterface wxe_persist_interface = {{0x0c, 1, [8] = 0xc0, [15] = 0x46}, {0x20, 3, [8] = 0xc0, [15] = 0x46}, // PSFactoryBuffer of ole32.dll
                                               methods, serve};
