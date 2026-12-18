// SPDX-License-Identifier: MIT
#pragma once
typedef struct { const void *data; size_t length; U editable; } DeltaInput;
typedef struct { void *data; size_t length; } DeltaOutput;
API int ApplyDeltaB(uint64_t, DeltaInput, DeltaInput, DeltaOutput *);
API int CreateDeltaB(uint64_t, uint64_t, uint64_t, DeltaInput, DeltaInput, DeltaInput, DeltaInput, DeltaInput,
                     const void *, U, DeltaOutput *);
API int DeltaFree(void *);
static int test_msdelta(void) {
    DeltaInput in = {"x", 1, 0}, empty = {NULL, 0, 0};
    DeltaOutput out = {&in, 1};
    if (ApplyDeltaB(0, in, in, &out) || GetLastError() != 50 || out.data || out.length ||
        CreateDeltaB(1, 0, 0, in, in, empty, empty, empty, NULL, 0, &out) ||
        GetLastError() != 50 || out.data || out.length || DeltaFree(&in) || GetLastError() != 87)
        return 212;
    return 0;
}
