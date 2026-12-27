// SPDX-License-Identifier: MIT
// IAsyncOperation and IAsyncOperationWithProgress. The work of an operation
// runs once, on a thread of its own or at once when it cannot block.
#pragma once
#include "object.h"
typedef struct RtAsync RtAsync;
// Returns an HRESULT and sets object (a string or an interface) or number.
typedef u32 (*RtWork)(RtAsync *);
struct RtAsync {
    RtObject base;
    u32 lock, state, error, told;
    void *handler, *progress;
    void *object; // the result, owned
    uint64_t number;
    RtWork work;
    void (*stop)(RtAsync *);  // breaks a running wait, may be NULL
    void (*clean)(RtAsync *); // releases the arguments
    void *args[4];
    u32 values[2];
};
typedef enum { RT_RESPONSE, RT_TEXT, RT_BUFFER, RT_STREAM, RT_COUNT, RT_READ, RT_LOAD, RT_ANSWER, RT_KINDS } RtResult;
enum { RT_RUNNING, RT_COMPLETED, RT_CANCELED, RT_FAILED };
RtAsync *rt_async(RtResult kind, RtWork work);
// Starts the work and passes on the operation with its reference.
u32 rt_start(RtAsync *, int may_block, void **out);
int rt_canceled(RtAsync *);
// Waits for an operation with progress and fetches its result. Canceling the
// outer operation, which may be NULL, cancels the inner one.
u32 rt_wait(void *operation, RtAsync *outer, void *result);
