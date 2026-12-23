// SPDX-License-Identifier: MIT
// Late-bound Automation across processes: GetIDsOfNames and Invoke of an
// IDispatch. Only names, numbers, strings and [in, out] values are copied.
// Interface pointers other than null and arrays are refused, never sent.
#pragma once
enum { LOCAL_NAMES = 4, LOCAL_DISPATCH = 5, LATE_ARGS = 16, LATE_NAME = 256 };
#define LATE_TYPE 0x80020005u // DISP_E_TYPEMISMATCH
static const Guid late_dispatch = {{0, 4, 2, [8] = 0xc0, [15] = 0x46}};

typedef struct { Variant *args; int32_t *named; u32 count, names; } LateParams; // DISPPARAMS
typedef struct LateError { // EXCEPINFO
    u16 code, reserved;
    u16 *source, *text, *help;
    u32 context;
    void *unused;
    u32 (__stdcall *fill)(struct LateError *);
    u32 status;
} LateError;
typedef struct { u8 *at, *end; u32 error; } LateBuffer;

// The interface has no table of its own. Seven slots are IDispatch itself.
static int late_shape(WxeInterface *shape, const Guid *iid) {
    if (!equal_id(iid, &late_dispatch)) return 0;
    *shape = (WxeInterface){.slots = 7};
    __builtin_memcpy(shape->iid, iid, 16);
    return 1;
}

static void late_put(LateBuffer *b, const void *data, u32 n) {
    if (b->error || (u32)(b->end - b->at) < n) {
        if (!b->error) b->error = 0x8007007a;
        return;
    }
    for (u32 i = 0; i < n; ++i) b->at[i] = ((const u8 *)data)[i];
    b->at += n;
}
static void late_word(LateBuffer *b, u32 value) { late_put(b, &value, 4); }
static void late_get(LateBuffer *b, void *data, u32 n) {
    int ok = !b->error && (u32)(b->end - b->at) >= n;
    if (!ok && !b->error) b->error = 0x8001000f; // RPC_E_INVALID_DATA
    for (u32 i = 0; i < n; ++i) ((u8 *)data)[i] = ok ? b->at[i] : 0;
    if (ok) b->at += n;
}
static u32 late_number(LateBuffer *b) {
    u32 value;
    late_get(b, &value, 4);
    return value;
}
static void late_put_text(LateBuffer *b, const u16 *text) {
    u32 bytes = text ? SysStringByteLen(text) : UINT32_MAX;
    late_word(b, bytes);
    if (text) late_put(b, text, bytes);
}
static u16 *late_get_text(LateBuffer *b) {
    u32 bytes = late_number(b);
    if (b->error || bytes == UINT32_MAX) return NULL;
    if ((u32)(b->end - b->at) < bytes) {
        b->error = 0x8001000f;
        return NULL;
    }
    u16 *text = SysAllocStringByteLen((const char *)b->at, bytes);
    if (!text) b->error = 0x8007000e;
    b->at += bytes;
    return text;
}

static u32 late_width(u32 type) {
    switch (type) {
    case 16: case 17: return 1;
    case 2: case 11: case 18: return 2;
    case 3: case 4: case 10: case 19: case 22: case 23: return 4;
    case 5: case 6: case 7: case 20: case 21: return 8;
    default: return 0;
    }
}
// A value or the target of a reference, whose storage has the plain type.
static void late_put_value(LateBuffer *b, u32 type, const void *data) {
    u32 width = late_width(type);
    if (width) late_put(b, data, width);
    else if (type == VT_BSTR) late_put_text(b, *(u16 *const *)data);
    else if (type == VT_DISPATCH || type == VT_UNKNOWN) {
        if (*(void *const *)data && !b->error) b->error = LATE_TYPE;
    } else if (type != VT_EMPTY && type != VT_NULL && !b->error) b->error = LATE_TYPE;
}
static void late_get_value(LateBuffer *b, Variant *out, u32 type) {
    *out = (Variant){0};
    u32 width = late_width(type);
    if (width) late_get(b, &out->bits, width);
    else if (type == VT_BSTR) out->string = late_get_text(b);
    else if (type != VT_EMPTY && type != VT_NULL && type != VT_DISPATCH && type != VT_UNKNOWN &&
             !b->error) b->error = LATE_TYPE;
    out->type = b->error ? VT_EMPTY : (u16)type;
}
static void late_put_variant(LateBuffer *b, const Variant *v) {
    // A reference to a VARIANT carries the inner value and one marker.
    u32 type = v->type;
    const void *data = &v->bits;
    if (type & VT_BYREF) {
        data = v->object;
        if (!data) { b->error = b->error ? b->error : LATE_TYPE; return; }
        if (type == (VT_BYREF | VT_VARIANT)) {
            const Variant *inner = data;
            late_word(b, type);
            if (inner->type & (VT_BYREF | VT_ARRAY)) { b->error = b->error ? b->error : LATE_TYPE; return; }
            late_word(b, inner->type);
            late_put_value(b, inner->type, &inner->bits);
            return;
        }
    }
    late_word(b, type);
    late_put_value(b, type & ~(u32)VT_BYREF, data);
}
// The cell owns the storage behind a reference, or is the value itself.
static u32 late_get_variant(LateBuffer *b, Variant *cell) {
    u32 type = late_number(b), plain = type & ~(u32)VT_BYREF;
    if (type == (VT_BYREF | VT_VARIANT)) {
        plain = late_number(b);
    } else if ((type & VT_BYREF) && !late_width(plain) && plain != VT_BSTR &&
               plain != VT_DISPATCH && plain != VT_UNKNOWN && !b->error) {
        b->error = LATE_TYPE;
    }
    if (plain > 0xfff && !b->error) b->error = LATE_TYPE;
    late_get_value(b, cell, plain);
    return b->error ? 0 : type;
}

static u32 late_names(Object *obj, LateBuffer *in, LateBuffer *out) {
    typedef u32 (__stdcall *Names)(Object *, const Guid *, u16 **, u32, u32, int32_t *);
    static const Guid none = {{0}};
    u32 locale = late_number(in), count = late_number(in);
    if (in->error || !count || count > LATE_ARGS) return INVALID_ARG;
    u16 *names[LATE_ARGS] = {0};
    int32_t ids[LATE_ARGS];
    for (u32 i = 0; i < count; ++i) {
        ids[i] = -1;
        names[i] = late_get_text(in);
        if (!names[i] && !in->error) in->error = INVALID_ARG;
    }
    if (in->at != in->end && !in->error) in->error = INVALID_ARG;
    if (!in->error) {
        late_word(out, ((Names)((void *const *)obj->vt)[5])(obj, &none, names, count, locale, ids));
        late_put(out, ids, count * 4);
    }
    for (u32 i = 0; i < count; ++i) SysFreeString(names[i]);
    return in->error ? in->error : out->error;
}

static u32 late_invoke(Object *obj, LateBuffer *in, LateBuffer *out) {
    typedef u32 (__stdcall *Invoke)(Object *, int32_t, const Guid *, u32, u16, LateParams *,
                                    Variant *, LateError *, u32 *);
    static const Guid none = {{0}};
    int32_t id = (int32_t)late_number(in), named[LATE_ARGS];
    u32 locale = late_number(in), flags = late_number(in), count = late_number(in);
    u32 names = late_number(in), wanted = late_number(in);
    if (in->error || count > LATE_ARGS || names > count || (flags & ~15u) || wanted > 1)
        return INVALID_ARG;
    late_get(in, named, names * 4);
    Variant cells[LATE_ARGS], args[LATE_ARGS], result = {0};
    u32 made = 0;
    for (; made < count && !in->error; ++made) {
        u32 type = late_get_variant(in, &cells[made]);
        args[made] = cells[made];
        if (type & VT_BYREF) {
            args[made] = (Variant){.type = (u16)type};
            args[made].object = type == (VT_BYREF | VT_VARIANT) ? (void *)&cells[made]
                                                                : (void *)&cells[made].bits;
        }
    }
    if (in->at != in->end && !in->error) in->error = INVALID_ARG;
    if (!in->error) {
        LateParams params = {args, named, count, names};
        LateError error = {0};
        u32 bad = 0;
        u32 hr = ((Invoke)((void *const *)obj->vt)[6])(obj, id, &none, locale, (u16)flags, &params,
                                                       wanted ? &result : NULL, &error, &bad);
        late_word(out, hr);
        late_word(out, bad);
        if (hr == 0x80020009) { // DISP_E_EXCEPTION
            if (error.fill) error.fill(&error);
            late_word(out, error.code);
            late_word(out, error.status);
            late_put_text(out, error.source);
            late_put_text(out, error.text);
        } else if (!(hr >> 31)) {
            for (u32 i = 0; i < count; ++i)
                if (args[i].type & VT_BYREF) late_put_variant(out, &args[i]);
            if (wanted) {
                if ((result.type & VT_BYREF) && !out->error) out->error = LATE_TYPE;
                late_put_variant(out, &result);
            }
        }
        SysFreeString(error.source);
        SysFreeString(error.text);
        SysFreeString(error.help);
    }
    VariantClear(&result);
    while (made) VariantClear(&cells[--made]);
    return in->error ? in->error : out->error;
}

// Every bound interface here derives from IDispatch.
static u32 late_serve(AutomationServer *server, LocalQuery *req, LocalResult *reply) {
    if (!server || !equal_id(&req->iid, &server->iid)) return LOCAL_NO_IID;
    LateBuffer in = {req->payload, (u8 *)req + 4 + req->size, 0};
    LateBuffer out = {reply->payload, (u8 *)reply + LOCAL_CAP + 4, 0};
    Object *obj = server->obj;
    obj->vt->add_ref(obj);
    u32 hr = req->operation == LOCAL_NAMES ? late_names(obj, &in, &out) : late_invoke(obj, &in, &out);
    obj->vt->release(obj);
    if (!hr) reply->size += (u32)(out.at - reply->payload);
    return hr;
}

#ifdef _M_IX86
// Store a returned value through the caller's reference and take its string.
static void late_commit(const Variant *target, Variant *value) {
    u32 type = target->type & ~(u32)VT_BYREF, width = late_width(type);
    if (type == VT_VARIANT) {
        VariantClear(target->object);
        *(Variant *)target->object = *value;
        value->type = VT_EMPTY;
    } else if (width) {
        for (u32 i = 0; i < width; ++i) ((u8 *)target->object)[i] = ((u8 *)&value->bits)[i];
    } else if (type == VT_BSTR) {
        SysFreeString(*(u16 **)target->object);
        *(u16 **)target->object = value->string;
        value->type = VT_EMPTY;
    }
}
#endif
