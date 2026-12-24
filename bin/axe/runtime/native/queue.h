// BLASTBufferQueue: the consumer end of a window surface.
#pragma once
#include <jni.h>

namespace axe {
struct Queue;
void bind_queues(JNIEnv *e);
// The layer of this queue is gone. With the mutex held.
void orphan(Queue *q);
// Without the mutex.
void destroy_orphans();
}  // namespace axe
