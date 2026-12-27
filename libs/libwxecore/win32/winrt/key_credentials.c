// SPDX-License-Identifier: MIT
#include "key_credentials.h"
#include "async.h"
#include "text.h"
static const RtId id_IKeyCredentialManagerStatics = {0x6aac468b, 0x0ef1, 0x4ce0, {0x82, 0x90, 0x41, 0x06, 0xda, 0x6a, 0x63, 0xb5}};
#define NOT_SUPPORTED 0x80070032u

static u32 no(RtAsync *a) {
    a->number = 0;
    return 0;
}
static u32 is_supported(RtFace *f, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    RtAsync *a = rt_async(RT_ANSWER, no);
    return a ? rt_start(a, 0, out) : RT_MEMORY;
}
// The other calls need the device. No key is made or claimed.
static u32 refuse(void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    return NOT_SUPPORTED;
}
static u32 renew(RtFace *f, void **out) { return (void)f, refuse(out); }
static u32 create(RtFace *f, void *name, u32 option, void **out) { return (void)f, (void)name, (void)option, refuse(out); }
static u32 open(RtFace *f, void *name, void **out) { return (void)f, (void)name, refuse(out); }
static u32 delete(RtFace *f, void *name, void **out) { return (void)f, (void)name, refuse(out); }

static void *const methods[] = {RT_BASE, (void *)is_supported, (void *)renew, (void *)create, (void *)open, (void *)delete};
static const u16 class_name[] = L"Windows.Security.Credentials.KeyCredentialManager";
static const RtClass factory = {class_name, sizeof(RtObject), 1, {{&id_IKeyCredentialManagerStatics, methods}}, NULL};
u32 rt_key_credentials_activation(const u16 *name, u32 length, const RtId *id, void **out) {
    if (!text_is(name, length, class_name)) return 0x80040154u;
    if (!id) return RT_NOT_IMPLEMENTED; // a static class has no objects
    RtObject *o = rt_new(&factory);
    if (!o) return RT_MEMORY;
    u32 e = rt_query(&o->face[0], id, out);
    rt_release(&o->face[0]);
    return e;
}
