// SPDX-License-Identifier: MIT
// Windowed DXGI presentation and swap chains for DirectComposition. The
// texture and window DC use independent strides. A chain with an HWND presents
// there, a composition chain hands its front buffer to the visuals.
#pragma once
#include "texture.h"

struct QueueBuffers;

typedef struct {
    unsigned width, height, numerator, denominator, format, scan, scaling;
    unsigned samples, quality, usage, buffers;
    uintptr_t window;
    int windowed;
    unsigned effect, flags;
} SwapDesc;
_Static_assert(sizeof(SwapDesc) == 72 && offsetof(SwapDesc,window) == 48, "DXGI swap descriptor");
typedef struct {
    unsigned width, height, format;
    int stereo;
    unsigned samples, quality, usage, buffers, scaling, effect, alpha, flags;
} SwapDesc1;
_Static_assert(sizeof(SwapDesc1) == 48, "DXGI 1.2 swap descriptor");
typedef struct {
    unsigned dirty;
    const int *rects; // left, top, right, bottom
    const int *scroll, *offset;
} PresentInfo;
_Static_assert(sizeof(PresentInfo) == 32, "DXGI present parameters");
enum { SWAP_BUFFERS = 16, SWAP_WAITABLE = 0x40, SWAP_LATENCY = 16, ALPHA_PREMULTIPLIED = 1, ALPHA_STRAIGHT = 2, ALPHA_IGNORE = 3 };
typedef struct {
    Object base;
    SwapDesc desc;
    D3DTexture *texture;
    // The current texture owns this invariant device. Resize creates the
    // next texture before dropping the old one. GetDevice must never read
    // through the replaceable texture pointer while a resize is in flight.
    Object *device;
    Object *factory;
    uintptr_t dc;
    unsigned frames;
    unsigned char busy;
    // Flip model. The texture is always buffer 0 and moves to the oldest
    // store after each frame. The other buffers follow in order, so the last
    // one holds the frame just shown. The composition lock guards the front.
    unsigned alpha, stretch, turn;
    float background[4];
    CpuSurface *ring[SWAP_BUFFERS], *front;
    D3DTexture *older[SWAP_BUFFERS]; // made on request, index 0 is unused
    uint64_t shown;
    // DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT: a semaphore that
    // gets one more count with each finished frame.
    uintptr_t waitable;
    unsigned latency;
    // A device of another library draws into textures of its own (provider.h).
    // Its frames are read back into the stores above, on a private device.
    Object *real, *context, *target, *staging;
    Object *earlier[SWAP_BUFFERS]; // like older
    // A Direct3D 12 queue draws into resources of its own (queue_buffers.h).
    Object *queue;
    struct QueueBuffers *drawn;
    // Full screen: the window's earlier place (x, y, width, height) and styles.
    unsigned char switching;
    int full, placed[4];
    unsigned style, ex_style;
} Swap;
typedef struct { unsigned numerator, denominator, scan, scaling; int windowed; } FullscreenDesc;
extern const void *const swap_methods[40];
