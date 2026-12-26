// SPDX-License-Identifier: MIT
#include "queue_buffers.h"
#include "provider.h"
#include "swapchain.h"

__declspec(dllimport) uintptr_t CreateEventW(void *, int, int, const uint16_t *);
__declspec(dllimport) unsigned WaitForSingleObject(uintptr_t, unsigned);
__declspec(dllimport) int CloseHandle(uintptr_t);

static const Guid queue_id = {0x0ec870a6,0x5d7e,0x4c22,{0x8c,0xfc,0x5b,0xaa,0xe0,0x76,0x16,0xed}};
static const Guid device_id = {0x189819f1,0x1db6,0x4b57,{0xbe,0x54,0x18,0x21,0x33,0x9b,0x85,0xf7}};
static const Guid resource_id = {0x696442be,0xa72e,0x4059,{0xbc,0x79,0x5b,0x5c,0x98,0x04,0x0f,0xad}};
static const Guid allocator_id = {0x6102dee4,0xaf59,0x4b09,{0xb9,0x99,0xb4,0x4d,0x73,0xf0,0x9b,0x24}};
static const Guid list_id = {0x5b160d0f,0xac1b,0x4185,{0x8b,0xa8,0xb3,0xae,0x42,0xa5,0xa4,0x55}};
static const Guid fence_id = {0x0a753dcf,0xc4d8,0x4b91,{0xad,0xf6,0xbe,0x5a,0x60,0xd9,0x5a,0x76}};

// Method slots of the public interfaces (d3d12.h).
enum { OBJECT_DEVICE = 7, RESOURCE_MAP = 8, RESOURCE_UNMAP = 9, QUEUE_EXECUTE = 10, QUEUE_SIGNAL = 14,
       QUEUE_DESC = 18, FENCE_VALUE = 8, FENCE_EVENT = 9, ALLOCATOR_RESET = 8, LIST_CLOSE = 9, LIST_RESET = 10,
       LIST_COPY_REGION = 16, LIST_BARRIER = 26, DEVICE_ALLOCATOR = 9, DEVICE_LIST = 12, DEVICE_COMMITTED = 27,
       DEVICE_FENCE = 36, DEVICE_REMOVED = 37 };
enum { HEAP_DEFAULT = 1, HEAP_READBACK = 3, STATE_COMMON = 0, STATE_COPY_TO = 0x400, STATE_COPY_FROM = 0x800,
       KIND_BUFFER = 1, KIND_TEXTURE = 3, LAYOUT_ROWS = 1, FLAG_TARGET = 1, PITCH_ALIGN = 256,
       REMOVED = 0x887a0005 };

typedef struct { unsigned type, page, pool, create, visible; } HeapKind;
typedef struct {
    unsigned kind;
    uint64_t align, width;
    unsigned height;
    uint16_t depth, mips;
    unsigned format, samples, quality, layout, flags;
} ResourceDesc;
typedef struct { unsigned type; int priority; unsigned flags, nodes; } QueueDesc;
typedef struct { unsigned type, flags; Object *resource; unsigned sub, before, after; } Barrier;
typedef struct {
    Object *resource;
    unsigned type; // 0: subresource, 1: placed footprint
    uint64_t offset;
    unsigned format, width, height, depth, pitch;
} CopyPlace;
_Static_assert(sizeof(HeapKind) == 20 && sizeof(ResourceDesc) == 56 && sizeof(QueueDesc) == 16 &&
               sizeof(Barrier) == 32 && sizeof(CopyPlace) == 48 && offsetof(CopyPlace,offset) == 16,
               "Direct3D 12 ABI");

struct QueueBuffers {
    Object *queue, *device, *allocator, *list, *fence, *readback;
    Object *buffer[SWAP_BUFFERS];
    uintptr_t done;
    uint64_t shown;
    unsigned count, current, width, height, format, pitch;
};

Object *queue_of(void *object) {
    void *queue = NULL;
    if (!object || REAL(object,COM_QUERY,const Guid *,void **)(object,&queue_id,&queue)) return NULL;
    // Only a queue for drawing commands can show pictures. A structure is
    // returned through a pointer behind the object.
    QueueDesc desc;
    ((QueueDesc *(*)(void *, QueueDesc *))((Object *)queue)->methods[QUEUE_DESC])(queue,&desc);
    if (!desc.type) return queue;
    real_release(queue);
    return NULL;
}
Hr queue_buffers_device(Object *queue, const Guid *iid, void **out) {
    return REAL(queue,OBJECT_DEVICE,const Guid *,void **)(queue,iid,out);
}
Hr queue_buffers_error(Object *queue) {
    Object *device = NULL;
    Hr hr = queue_buffers_device(queue,&device_id,(void **)&device);
    if (!hr) hr = REAL(device,DEVICE_REMOVED)(device);
    real_release(device);
    return hr;
}
static Hr make_resource(QueueBuffers *b, unsigned heap, const ResourceDesc *desc, unsigned state, Object **out) {
    HeapKind kind = {heap,0,0,1,1};
    return REAL(b->device,DEVICE_COMMITTED,const HeapKind *,unsigned,const ResourceDesc *,unsigned,const void *,
                const Guid *,Object **)(b->device,&kind,0,desc,state,NULL,&resource_id,out);
}
Hr queue_buffers_make(Object *queue, unsigned count, unsigned w, unsigned h, unsigned format, QueueBuffers **out) {
    *out = NULL;
    QueueBuffers *b = HeapAlloc(GetProcessHeap(),8,sizeof *b);
    if (!b) return NO_MEMORY;
    REAL(queue,COM_RETAIN)(queue);
    b->queue = queue;
    b->count = count;
    b->width = w;
    b->height = h;
    b->format = format;
    b->pitch = (w * 4 + PITCH_ALIGN - 1) & ~(PITCH_ALIGN - 1u);
    b->done = CreateEventW(NULL,0,0,NULL);
    Hr hr = b->done ? queue_buffers_device(queue,&device_id,(void **)&b->device) : NO_MEMORY;
    if (!hr) hr = REAL(b->device,DEVICE_ALLOCATOR,unsigned,const Guid *,Object **)(b->device,0,&allocator_id,&b->allocator);
    if (!hr) hr = REAL(b->device,DEVICE_LIST,unsigned,unsigned,Object *,void *,const Guid *,Object **)
                      (b->device,0,0,b->allocator,NULL,&list_id,&b->list);
    if (!hr) hr = REAL(b->list,LIST_CLOSE)(b->list);
    if (!hr) hr = REAL(b->device,DEVICE_FENCE,uint64_t,unsigned,const Guid *,Object **)(b->device,0,0,&fence_id,&b->fence);
    ResourceDesc rows = {KIND_BUFFER,0,(uint64_t)b->pitch * h,1,1,1,0,1,0,LAYOUT_ROWS,0};
    if (!hr) hr = make_resource(b,HEAP_READBACK,&rows,STATE_COPY_TO,&b->readback);
    ResourceDesc image = {KIND_TEXTURE,0,w,h,1,1,format,1,0,0,FLAG_TARGET};
    for (unsigned i = 0; i < count && !hr; ++i) hr = make_resource(b,HEAP_DEFAULT,&image,STATE_COMMON,&b->buffer[i]);
    if (hr) {
        queue_buffers_drop(b);
        return hr;
    }
    *out = b;
    return 0;
}
void queue_buffers_drop(QueueBuffers *b) {
    if (!b) return;
    for (unsigned i = 0; i < SWAP_BUFFERS; ++i) real_release(b->buffer[i]);
    real_release(b->readback);
    real_release(b->fence);
    real_release(b->list);
    real_release(b->allocator);
    real_release(b->device);
    real_release(b->queue);
    if (b->done) CloseHandle(b->done);
    HeapFree(GetProcessHeap(),0,b);
}
int queue_buffers_held(QueueBuffers *b) {
    int held = 0;
    for (unsigned i = 0; b && i < b->count; ++i) held |= real_held(b->buffer[i]);
    return held;
}
unsigned queue_buffers_index(const QueueBuffers *b) { return __atomic_load_n(&b->current,__ATOMIC_ACQUIRE); }
Hr queue_buffers_get(QueueBuffers *b, unsigned index, const Guid *iid, void **out) {
    Object *buffer = b->buffer[index];
    return REAL(buffer,COM_QUERY,const Guid *,void **)(buffer,iid,out);
}
static void turn_state(QueueBuffers *b, Object *buffer, unsigned before, unsigned after) {
    Barrier change = {0,0,buffer,0,before,after};
    ((void (*)(Object *, unsigned, const Barrier *))b->list->methods[LIST_BARRIER])(b->list,1,&change);
}
Hr queue_buffers_fetch(QueueBuffers *b, CpuSurface *to) {
    Object *buffer = b->buffer[b->current];
    Hr hr = REAL(b->allocator,ALLOCATOR_RESET)(b->allocator);
    if (!hr) hr = REAL(b->list,LIST_RESET,Object *,void *)(b->list,b->allocator,NULL);
    if (hr) return hr;
    turn_state(b,buffer,STATE_COMMON,STATE_COPY_FROM);
    CopyPlace from = {.resource = buffer};
    CopyPlace rows = {b->readback,1,0,b->format,b->width,b->height,1,b->pitch};
    ((void (*)(Object *, const CopyPlace *, unsigned, unsigned, unsigned, const CopyPlace *, const void *))
         b->list->methods[LIST_COPY_REGION])(b->list,&rows,0,0,0,&from,NULL);
    turn_state(b,buffer,STATE_COPY_FROM,STATE_COMMON);
    hr = REAL(b->list,LIST_CLOSE)(b->list);
    if (hr) return hr;
    ((void (*)(Object *, unsigned, Object *const *))b->queue->methods[QUEUE_EXECUTE])(b->queue,1,&b->list);
    uint64_t frame = ++b->shown;
    hr = REAL(b->queue,QUEUE_SIGNAL,Object *,uint64_t)(b->queue,b->fence,frame);
    if (hr) return hr;
    // The event also fires when the device is lost. The value tells them apart.
    uint64_t (*reached)(Object *) = (uint64_t (*)(Object *))b->fence->methods[FENCE_VALUE];
    if (reached(b->fence) < frame) {
        hr = REAL(b->fence,FENCE_EVENT,uint64_t,uintptr_t)(b->fence,frame,b->done);
        if (hr) return hr;
        WaitForSingleObject(b->done,~0u);
    }
    if (reached(b->fence) == ~0ull) return REMOVED;
    unsigned char *pixels = NULL;
    hr = REAL(b->readback,RESOURCE_MAP,unsigned,const void *,void **)(b->readback,0,NULL,(void **)&pixels);
    if (hr) return hr;
    for (unsigned y = 0; y < b->height; ++y)
        __builtin_memcpy(to->pixels + (size_t)y * to->pitch,pixels + (size_t)y * b->pitch,(size_t)b->width * 4);
    const size_t nothing[2] = {0,0}; // nothing was written
    ((void (*)(Object *, unsigned, const void *))b->readback->methods[RESOURCE_UNMAP])(b->readback,0,nothing);
    __atomic_store_n(&b->current,(b->current + 1) % b->count,__ATOMIC_RELEASE);
    return 0;
}
