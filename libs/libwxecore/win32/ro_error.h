// SPDX-License-Identifier: MIT
// Both interfaces share the existing per-thread COM error slot in apartment.c.
// GetErrorInfo consumes the slot. The queried interface owns its own reference.
#include "automation.h"
typedef struct Restricted Restricted;
typedef struct { void *const *methods; Restricted *owner; } ErrorFace;
struct Restricted {
    ErrorFace normal, restricted;
    u32 refs, code, size;
    u16 text[];
};
extern u32 __stdcall SetErrorInfo(u32, ErrorFace *);
extern u32 __stdcall GetErrorInfo(u32, ErrorFace **);
#ifdef _M_IX86
__declspec(noreturn) void __stdcall ExitProcess(u32);
#define WxeExitProcess ExitProcess
#else
__declspec(dllimport) __declspec(noreturn) void WxeExitProcess(u32);
#endif

static const u32 restricted_iid[] = {0x82ba7092, 0x427d4c88, 0xdd16bca7, 0x7eb6fe93};
static int error_iid(const u32 *a, const u32 *b) {
    return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3];
}
static u32 __stdcall error_add(ErrorFace *self) {
    return __atomic_add_fetch(&self->owner->refs, 1, __ATOMIC_RELAXED);
}
static u32 __stdcall error_drop(ErrorFace *self) {
    Restricted *e = self->owner;
    u32 refs = __atomic_sub_fetch(&e->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(e);
    return refs;
}
static u32 __stdcall error_query(ErrorFace *self, const u32 *id, void **out) {
    static const u32 unknown[] = {0, 0, 0xc0, 0x46000000};
    static const u32 info[] = {0x1cf2b120, 0x101b547d, 0x0008658e, 0x19d12b2b};
    if (!id || !out) return POINTER;
    *out = NULL;
    if (error_iid(id, restricted_iid)) *out = &self->owner->restricted;
    else if (error_iid(id, unknown) || error_iid(id, info)) *out = &self->owner->normal;
    else return 0x80004002;
    error_add(self);
    return 0;
}
static u32 __stdcall error_guid(ErrorFace *self, u32 *out) {
    (void)self;
    if (!out) return POINTER;
    out[0] = out[1] = out[2] = out[3] = 0;
    return 0;
}
static u32 __stdcall error_empty(ErrorFace *self, u16 **out) {
    (void)self;
    if (!out) return POINTER;
    *out = NULL;
    return 0;
}
static u32 __stdcall error_text(ErrorFace *self, u16 **out) {
    if (!out) return POINTER;
    Restricted *e = self->owner;
    *out = SysAllocStringLen(e->text, e->size);
    return *out ? 0 : NO_MEMORY;
}
static u32 __stdcall error_details(ErrorFace *self, u16 **desc, u32 *code, u16 **message, u16 **sid) {
    if (!desc || !code || !message || !sid) return POINTER;
    *code = self->owner->code;
    *sid = *message = NULL;
    u32 hr = error_text(self, desc);
    if (!hr && (hr = error_text(self, message))) {
        SysFreeString(*desc);
        *desc = NULL;
    }
    return hr;
}
static u32 __stdcall error_help(ErrorFace *self, u32 *out) {
    (void)self;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
static void *const restricted_methods[] = {error_query, error_add, error_drop, error_details, error_empty};
static void *const error_methods[] = {error_query, error_add, error_drop, error_guid, error_empty,
                                      error_text, error_empty, error_help};

u32 WIN(SetRestrictedErrorInfo, 4) SetRestrictedErrorInfo(ErrorFace *info) {
    if (info && info->methods != restricted_methods) return INVALID;
    return SetErrorInfo(0, info ? &info->owner->normal : NULL);
}
u32 WIN(GetRestrictedErrorInfo, 4) GetRestrictedErrorInfo(void **out) {
    if (!out) return POINTER;
    *out = NULL;
    ErrorFace *info;
    u32 hr = GetErrorInfo(0, &info);
    if (hr) return hr;
    typedef u32 (__stdcall *Query)(ErrorFace *, const u32 *, void **);
    typedef u32 (__stdcall *Release)(ErrorFace *);
    hr = ((Query)info->methods[0])(info, restricted_iid, out);
    ((Release)info->methods[2])(info);
    return hr == 0x80004002 ? 1 : hr;
}

int WIN(RoOriginateErrorW, 12) RoOriginateErrorW(u32 code, u32 max, const u16 *text) {
    if (!(code >> 31)) return 0;
    u32 n = 0;
    if (text) while (n < max && n < 511 && text[n]) ++n;
    if (!n) {
        text = L"Unspecified error";
        n = 17;
    }
    Restricted *e = malloc(sizeof(*e) + n * sizeof(u16));
    if (!e) return 0;
    e->normal = (ErrorFace){error_methods, e};
    e->restricted = (ErrorFace){restricted_methods, e};
    e->refs = 1;
    e->code = code;
    e->size = n;
    for (u32 i = 0; i < n; ++i) e->text[i] = text[i];
    u32 hr = SetRestrictedErrorInfo(&e->restricted);
    error_drop(&e->normal);
    return !hr;
}
int WIN(RoOriginateError, 8) RoOriginateError(u32 code, const String *message) {
    return RoOriginateErrorW(code, length(message), data(message));
}
// The exception of the language itself is not kept, its error is.
int WIN(RoOriginateLanguageException, 12) RoOriginateLanguageException(u32 code, const String *message, void *exception) {
    (void)exception;
    return RoOriginateError(code, message);
}
int WIN(RoTransformError, 12) RoTransformError(u32 old, u32 code, const String *message) {
    if (old == code || !((old | code) >> 31)) return 0;
    return code >> 31 ? RoOriginateError(code, message) : !SetRestrictedErrorInfo(NULL);
}
__declspec(noreturn) void WIN(RoFailFastWithErrorContext, 4) RoFailFastWithErrorContext(u32 code) {
    WxeExitProcess(code);
}
