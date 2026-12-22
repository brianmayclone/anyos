// SPDX-License-Identifier: MIT
// Invoked by windows_automation_abi.rs. Exercise the exact PE32 header.
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "../../libs/libwxecore/automation_abi.h"

int main(void) {
    unsigned char storage[WXE_ABI_MAX_BYTES + 2], iid[16];
    memset(iid, 0x42, sizeof(iid));
    unsigned char *blob = storage + 1; // deliberately unaligned
    unsigned len = fread(blob, 1, WXE_ABI_MAX_BYTES + 1, stdin);
    WxeInterface t;
    assert(len == 104 && wxe_abi_decode(&t, iid, blob, len));
    assert(t.count == 2 && t.slots == 9 && !memcmp(t.iid, iid, 16));
    assert(!wxe_abi_method(&t, 6) && !wxe_abi_method(&t, 9));
    const WxeMethod *m = wxe_abi_method(&t, 7);
    assert(m && m->dispid == -3 && m->words == 3 && m->count == 3);
    assert(m->args[0].vt == 8 && m->args[1].vt == 11);
    assert(m->args[2].flags == 10 && m->args[2].pointers == 1);
    assert(wxe_abi_method(&t, 8)->words == 0);
    for (unsigned i = 0; i < len; ++i) {
        assert(!wxe_abi_decode(&t, iid, blob, i));
        assert(!wxe_abi_method(&t, 7));
    }
    assert(!wxe_abi_decode(&t, iid, blob, len + 1));
    const unsigned indices[] = {0, 3, 5, 20, 21, 22, 28, 29, 30, 31, 32, 33,
                                34, 35, 44, 68, 69, 70, 71, 103};
    for (unsigned i = 0; i < sizeof(indices) / sizeof(*indices); ++i) {
        blob[indices[i]] ^= 255;
        assert(!wxe_abi_decode(&t, iid, blob, len));
        assert(!wxe_abi_method(&t, 7));
        blob[indices[i]] ^= 255;
    }
    return 0;
}
