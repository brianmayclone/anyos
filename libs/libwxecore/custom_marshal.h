// SPDX-License-Identifier: MIT
// Objects with an IMarshal of their own, such as those of the .NET runtime.
// Within the process their data goes to the class that they name, which makes
// the pointer for the receiver. The data waits here under the token of its
// message and serves once.
#pragma once
typedef struct CustomTransfer {
    struct CustomTransfer *next;
    Guid token, class;
    ClassStream *data;
} CustomTransfer;
static CustomTransfer *custom_transfers;

static CustomTransfer *custom_take(const Guid *token) {
    enter();
    CustomTransfer **at = &custom_transfers;
    while (*at && !equal_id(&(*at)->token, token)) at = &(*at)->next;
    CustomTransfer *t = *at;
    if (t) *at = t->next;
    leave();
    return t;
}
static void custom_free(CustomTransfer *t) {
    ((Object *)t->data)->vt->release((Object *)t->data);
    free(t);
}
// Takes the data out of the way of `t`: over UnmarshalInterface, or over
// ReleaseMarshalData without `out`.
static uint32_t custom_finish(CustomTransfer *t, const Guid *iid, void **out) {
    static const Guid factory_id = {{1, [8] = 0xc0, [15] = 0x46}}, marshal = {{3, [8] = 0xc0, [15] = 0x46}};
    void *factory = NULL, *made = NULL;
    uint32_t hr = CoGetClassObject(&t->class, INPROC_SERVER, NULL, &factory_id, &factory);
    if (!hr) {
        hr = ((Object *)factory)->vt->create(factory, NULL, &marshal, &made);
        ((Object *)factory)->vt->release(factory);
    }
    if (!hr) hr = t->data->vt->seek(t->data, 0, 0, NULL);
    if (!hr) {
        void *const *methods = *(void *const **)made;
        if (out) hr = ((uint32_t (API *)(void *, void *, const Guid *, void **))methods[6])(made, t->data, iid, out);
        else hr = ((uint32_t (API *)(void *, void *))methods[7])(made, t->data);
    }
    if (made) ((Object *)made)->vt->release(made);
    if (hr && out) com_log("interface", iid, "was refused by its own marshaler:", hr);
    custom_free(t);
    return hr;
}
// Whether the object went into a transfer named `token`.
static int custom_put(Object *object, const Guid *iid, const Guid *token) {
    static const Guid standard = {{0x17, [8] = 0xc0, [15] = 0x46}}, none;
    CustomTransfer t = {.token = *token};
    Object *marshaler = own_marshaler(object, &t.class);
    if (!marshaler) return 0;
    uint32_t hr = 1;
    void *face = NULL;
    if (!equal_id(&t.class, &standard) && !equal_id(&t.class, &none)) hr = object->vt->query(object, iid, &face);
    if (!hr) hr = CreateStreamOnHGlobal(NULL, 1, &t.data);
    if (!hr) {
        typedef uint32_t (API *Write)(void *, void *, const Guid *, void *, uint32_t, void *, uint32_t);
        hr = ((Write)(*(void *const **)marshaler)[5])(marshaler, t.data, iid, face, 3, NULL, 0); // MSHCTX_INPROC
        CustomTransfer *entry = hr ? NULL : malloc(sizeof *entry);
        if (entry) {
            *entry = t;
            enter();
            entry->next = custom_transfers;
            custom_transfers = entry;
            leave();
        } else {
            ((Object *)t.data)->vt->release((Object *)t.data);
            hr = 1;
        }
    }
    if (face) ((Object *)face)->vt->release(face);
    marshaler->vt->release(marshaler);
    return !hr;
}
static void custom_drop(const Guid *token) {
    CustomTransfer *t = custom_take(token);
    if (t) custom_finish(t, NULL, NULL);
}
