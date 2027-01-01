// SPDX-License-Identifier: MIT
// Synchronous, single-threaded guest probe. No driver or decoder involved.
#define SM_CAPACITY 65536
#include "../windows_video_submit_model.h"
_Static_assert(sizeof(Payload)==24 && __builtin_offsetof(Payload,data)==8 &&
               __builtin_offsetof(Payload,size)==16, "Win64 Rust Payload ABI");

_Static_assert(sizeof(Payload)==24 && __builtin_offsetof(Payload,data)==8 &&
               __builtin_offsetof(Payload,size)==16, "Win64 Rust payload ABI");

int anyos_dxva_submit_model(const Payload *actual,const Payload *expected,U count) {
    if (!actual || !expected || (count!=3 && count!=4)) return 0;
    for (U i=0;i<count;i++) {
        if (!actual[i].data || !expected[i].data ||
            !expected[i].size || expected[i].size>SM_CAPACITY ||
            actual[i].size!=expected[i].size || actual[i].type!=expected[i].type)
            return 0;
    }
    // Begin, one Get/Release pair per payload, Submit, End. With a short
    // bitstream buffer the final Release and End remain mandatory.
    Q success=count==4 ? 12323232345ULL : 123232345;
    Q rejected=count==4 ? 1232323235 : 12323235;
    return sm_check(actual,expected,count,SM_OK,success) &&
           sm_check(actual,expected,count,SM_SHORT_FINAL,rejected);
}
