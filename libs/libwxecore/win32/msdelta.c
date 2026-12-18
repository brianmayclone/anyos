// SPDX-License-Identifier: MIT
// Optional MSDelta entry points for the loader. No PA19/PA30 codec is
// available in WXE yet. A caller must use a full payload or report failure.
// In particular, never identify unchanged input as a reconstructed target.
#include "dispatcher.h"

typedef struct {
    const void *data;
    size_t size;
    int editable;
} Input;
typedef struct {
    void *data;
    size_t size;
} Output;
_Static_assert(sizeof(Input) == sizeof(void *) * 3, "DELTA_INPUT");
_Static_assert(sizeof(Output) == sizeof(void *) * 2, "DELTA_OUTPUT");

static int unavailable(Output *out) {
    if (out)
        *out = (Output){0};
    SetLastError(out ? 50 : 87);
    return 0;
}

int WIN(ApplyDeltaB, 36) ApplyDeltaB(uint64_t flags, Input source, Input delta, Output *target) {
    (void)flags;
    (void)source;
    (void)delta;
    return unavailable(target);
}

int WIN(CreateDeltaB, 96) CreateDeltaB(uint64_t types, uint64_t set, uint64_t reset, Input source,
                                       Input target, Input from, Input to, Input options,
                                       const void *time, u32 algorithm, Output *delta) {
    (void)types;
    (void)set;
    (void)reset;
    (void)source;
    (void)target;
    (void)from;
    (void)to;
    (void)options;
    (void)time;
    (void)algorithm;
    return unavailable(delta);
}

int WIN(DeltaFree, 4) DeltaFree(void *data) {
    (void)data;
    // We currently never allocate a delta buffer. Do not free arbitrary
    // pointers passed by a caller.
    SetLastError(87);
    return 0;
}
