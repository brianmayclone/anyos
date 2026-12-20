// SPDX-License-Identifier: MIT
// Snapshot registration IDs, not callback addresses. An earlier handler may
// unregister itself or a later handler while we run it without holding a lock.
enum { VECTOR_LIMIT = 64 };
static struct { uintptr_t id; Filter callback; } vectors[VECTOR_LIMIT];
static uint32_t vector_count;
static uintptr_t next_vector;
static uint8_t vector_busy;

static void lock_vectors(void) {
    while (__atomic_test_and_set(&vector_busy, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
}

static void unlock_vectors(void) {
    __atomic_clear(&vector_busy, __ATOMIC_RELEASE);
}

typedef void *VectorHandle;
VectorHandle WIN(AddVectoredExceptionHandler, 8) AddVectoredExceptionHandler(uint32_t first, Filter callback) {
    if (!callback)
        return NULL;
    lock_vectors();
    if (vector_count == VECTOR_LIMIT) {
        unlock_vectors();
        return NULL;
    }
    uint32_t pos = first ? 0 : vector_count;
    for (uint32_t i = vector_count; i > pos; --i)
        vectors[i] = vectors[i - 1];
    uintptr_t id = ++next_vector;
    if (!id) id = ++next_vector;
    vectors[pos].id = id;
    vectors[pos].callback = callback;
    ++vector_count;
    unlock_vectors();
    return (void *)id;
}

uint32_t WIN(RemoveVectoredExceptionHandler, 4) RemoveVectoredExceptionHandler(void *handle) {
    lock_vectors();
    for (uint32_t i = 0; i < vector_count; ++i) {
        if (vectors[i].id != (uintptr_t)handle)
            continue;
        --vector_count;
        for (; i < vector_count; ++i)
            vectors[i] = vectors[i + 1];
        unlock_vectors();
        return 1;
    }
    unlock_vectors();
    return 0;
}

static int dispatch_vectors(Pointers *info) {
    uintptr_t ids[VECTOR_LIMIT];
    lock_vectors();
    uint32_t count = vector_count;
    for (uint32_t i = 0; i < count; ++i)
        ids[i] = vectors[i].id;
    unlock_vectors();
    for (uint32_t i = 0; i < count; ++i) {
        Filter callback = NULL;
        lock_vectors();
        for (uint32_t j = 0; j < vector_count; ++j) {
            if (vectors[j].id == ids[i]) {
                callback = vectors[j].callback;
                break;
            }
        }
        unlock_vectors();
        if (callback && callback(info) == -1)
            return 1;
    }
    return 0;
}
