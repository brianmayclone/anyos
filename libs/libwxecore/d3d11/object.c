// SPDX-License-Identifier: MIT
// What all COM objects of DXGI and Direct3D share.
#include "object.h"
#include "device.h"

const Guid iid_unknown = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
const Guid iid_dxgi_object = {0xaec22fb8,0x76f3,0x4639,{0x9b,0xe0,0x28,0xeb,0x43,0xa6,0x7a,0x2e}};
int guid_equal(const Guid *a, const Guid *b) {
    return !__builtin_memcmp(a, b, sizeof(*a));
}
unsigned com_retain(Object *f) {
    return __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED);
}
unsigned com_release(Object *f) {
    unsigned n = __atomic_sub_fetch(&f->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        d3d_cleanup(f);
        HeapFree(GetProcessHeap(), 0, f);
    }
    return n;
}
Hr com_set_data(Object *f, const Guid *id, unsigned size, const void *data) {
    (void)f; (void)id; (void)size; (void)data;
    return UNSUPPORTED;
}
Hr com_set_interface(Object *f, const Guid *id, void *data) {
    return com_set_data(f, id, sizeof(data), data);
}
Hr com_get_data(Object *f, const Guid *id, unsigned *size, void *data) {
    (void)f; (void)data;
    if (!size || !id) return INVALID_CALL;
    *size = 0;
    return NOT_FOUND;
}
Hr com_no_parent(Object *f, const Guid *id, void **out) {
    (void)f; (void)id;
    if (!out) return INVALID_CALL;
    *out = NULL;
    return NO_INTERFACE;
}
unsigned com_zero(Object *o) { (void)o; return 0; }
Hr com_unsupported(Object *o, ...) { (void)o; return 0x80004001; }
