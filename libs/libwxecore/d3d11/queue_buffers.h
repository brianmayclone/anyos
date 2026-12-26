// SPDX-License-Identifier: MIT
// The buffers of a swap chain on a Direct3D 12 command queue. The application
// draws into them on its own queue. A shown one is read back into a software
// surface, so windows and visuals take it like any other frame.
#pragma once
#include "cpu_surface.h"

typedef struct QueueBuffers QueueBuffers;

// The ID3D12CommandQueue behind OBJECT with a reference, or NULL.
Object *queue_of(void *object);
Hr queue_buffers_make(Object *queue, unsigned count, unsigned w, unsigned h, unsigned format, QueueBuffers **out);
void queue_buffers_drop(QueueBuffers *b);
// Whether the application still holds a buffer.
int queue_buffers_held(QueueBuffers *b);
unsigned queue_buffers_index(const QueueBuffers *b);
Hr queue_buffers_get(QueueBuffers *b, unsigned index, const Guid *iid, void **out);
Hr queue_buffers_device(Object *queue, const Guid *iid, void **out);
Hr queue_buffers_error(Object *queue);
// Copies the current buffer after all work already on the queue, waits for it
// and moves on to the next buffer.
Hr queue_buffers_fetch(QueueBuffers *b, CpuSurface *to);
