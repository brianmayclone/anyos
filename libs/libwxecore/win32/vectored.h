// SPDX-License-Identifier: MIT
// Snapshot registration IDs, not callback addresses. An earlier handler may
// unregister itself or a later handler while we run it without holding a lock.
enum { VECTOR_LIMIT = 64 };
typedef struct {
    uint32_t count;
    struct { uintptr_t id; Filter callback; } at[VECTOR_LIMIT];
} Vectors;
// The second list hears of an exception after which the program goes on.
static Vectors vectors, continue_vectors;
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
static VectorHandle add_vector(Vectors *list, uint32_t first, Filter callback) {
    if (!callback)
        return NULL;
    lock_vectors();
    if (list->count == VECTOR_LIMIT) {
        unlock_vectors();
        return NULL;
    }
    uint32_t pos = first ? 0 : list->count;
    for (uint32_t i = list->count; i > pos; --i)
        list->at[i] = list->at[i - 1];
    uintptr_t id = ++next_vector;
    if (!id) id = ++next_vector;
    list->at[pos].id = id;
    list->at[pos].callback = callback;
    ++list->count;
    unlock_vectors();
    return (void *)id;
}

static uint32_t remove_vector(Vectors *list, void *handle) {
    lock_vectors();
    for (uint32_t i = 0; i < list->count; ++i) {
        if (list->at[i].id != (uintptr_t)handle)
            continue;
        --list->count;
        for (; i < list->count; ++i)
            list->at[i] = list->at[i + 1];
        unlock_vectors();
        return 1;
    }
    unlock_vectors();
    return 0;
}

VectorHandle WIN(AddVectoredExceptionHandler, 8) AddVectoredExceptionHandler(uint32_t first, Filter callback) {
    return add_vector(&vectors, first, callback);
}
uint32_t WIN(RemoveVectoredExceptionHandler, 4) RemoveVectoredExceptionHandler(void *handle) {
    return remove_vector(&vectors, handle);
}
VectorHandle WIN(AddVectoredContinueHandler, 8) AddVectoredContinueHandler(uint32_t first, Filter callback) {
    return add_vector(&continue_vectors, first, callback);
}
uint32_t WIN(RemoveVectoredContinueHandler, 4) RemoveVectoredContinueHandler(void *handle) {
    return remove_vector(&continue_vectors, handle);
}

static int dispatch_vectors(Vectors *list, Pointers *info) {
    uintptr_t ids[VECTOR_LIMIT];
    lock_vectors();
    uint32_t count = list->count;
    for (uint32_t i = 0; i < count; ++i)
        ids[i] = list->at[i].id;
    unlock_vectors();
    for (uint32_t i = 0; i < count; ++i) {
        Filter callback = NULL;
        lock_vectors();
        for (uint32_t j = 0; j < list->count; ++j) {
            if (list->at[j].id == ids[i]) {
                callback = list->at[j].callback;
                break;
            }
        }
        unlock_vectors();
        if (callback && callback(info) == -1)
            return 1;
    }
    return 0;
}
