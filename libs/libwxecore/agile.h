// SPDX-License-Identifier: MIT
// Objects that every thread of their process may call directly: those with
// IAgileObject, and those with an IMarshal that hands out the object itself
// within the process, as that of CoCreateFreeThreadedMarshaler does.
#pragma once
static const Guid agile_object = {{0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};

// The IMarshal of an object and the class that it names for a transfer within
// the process, or NULL. The caller releases it.
static Object *own_marshaler(Object *object, Guid *class) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}}, marshal = {{3, [8] = 0xc0, [15] = 0x46}};
    void *view = NULL;
    if (object->vt->query(object, &marshal, &view) || !view) return NULL;
    typedef uint32_t (API *ClassOf)(void *, const Guid *, void *, uint32_t, void *, uint32_t, Guid *);
    *class = (Guid){{0}};
    if (!(*(const ClassOf *const *)view)[3](view, &unknown, object, 3, NULL, 0, class)) return view; // MSHCTX_INPROC
    ((Object *)view)->vt->release(view);
    return NULL;
}
static int is_agile(Object *object) {
    static const Guid free_threaded = {{0x3a, 3, [8] = 0xc0, [15] = 0x46}};
    void *view = NULL;
    Guid class;
    if (!object->vt->query(object, &agile_object, &view) && view) {
        ((Object *)view)->vt->release(view);
        return 1;
    }
    Object *marshaler = own_marshaler(object, &class);
    if (!marshaler) return 0;
    marshaler->vt->release(marshaler);
    return equal_id(&class, &free_threaded);
}
