// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_output.h"

static int hardware_adapter(const Adapter *a) {
    return !(a->flags&3) && a->vendor && a->device && a->luid &&
           !(a->vendor==0x1414 && a->device==0x8c);
}

static int same_adapter(const Adapter *a,U vendor,U device,Q luid) {
    return hardware_adapter(a) && a->vendor==vendor && a->device==device && a->luid==luid;
}

// Keep the identity from enumeration through device creation. A later
// GetDesc1 must never replace it, even when the PCI IDs stay the same.
static inline Obj *select_adapter(Obj *factory,U vendor,U device,Q *luid) {
    Obj *chosen=0;
    Q selected=0;
    for (U i=0;i<64;i++) {
        Obj *adapter=0;
        int hr=FN(factory,12,U,Obj **)(factory,i,&adapter);
        if ((U)hr==0x887a0002) {
            if (chosen) *luid=selected;
            return chosen;
        }
        if (hr || !adapter) break;
        Adapter a;
        if (FN(adapter,10,Adapter *)(adapter,&a)) {
            release(adapter);
            break;
        }
        if (hardware_adapter(&a) && a.vendor==vendor && a.device==device) {
            if (chosen) { release(adapter); break; }
            chosen=adapter;
            selected=a.luid;
        } else release(adapter);
    }
    // Duplicate match, incomplete enumeration or unreadable description.
    release(chosen);
    return 0;
}
