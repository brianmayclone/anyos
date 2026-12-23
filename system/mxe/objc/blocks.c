/* Copies and frees blocks. macOS has this in libSystem. The layout is the
 * block ABI of the Clang documentation. */
#include <Block_private.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

void *_NSConcreteStackBlock[32], *_NSConcreteMallocBlock[32], *_NSConcreteAutoBlock[32], *_NSConcreteFinalizingBlock[32],
    *_NSConcreteGlobalBlock[32], *_NSConcreteWeakBlockVariable[32];

static void nothing(const void *object) {}
static void (*retain_object)(const void *) = nothing, (*release_object)(const void *) = nothing;
void _Block_use_objects(void (*retain)(const void *), void (*release)(const void *)) {
  retain_object = retain, release_object = release;
}

/* The count is in steps of two, bit 0 marks a block that is being freed. */
static void retain(volatile int32_t *flags) {
  int32_t old = atomic_load((_Atomic int32_t *)flags);
  do {
    if ((old & BLOCK_REFCOUNT_MASK) == BLOCK_REFCOUNT_MASK) return;
  } while (!atomic_compare_exchange_weak((_Atomic int32_t *)flags, &old, old + 2));
}
/* A count that reached its limit stays there, so the block is never freed. */
static int release(volatile int32_t *flags) {
  int32_t old = atomic_load((_Atomic int32_t *)flags), new;
  do {
    int32_t count = old & BLOCK_REFCOUNT_MASK;
    if (count == BLOCK_REFCOUNT_MASK || count == 0) return 0;
    new = count == 2 ? old - 1 : old - 2;
  } while (!atomic_compare_exchange_weak((_Atomic int32_t *)flags, &old, new));
  return (old & BLOCK_REFCOUNT_MASK) == 2;
}

void *_Block_copy(const void *from) {
  struct Block_layout *block = (struct Block_layout *)from;
  if (!block) return NULL;
  if (block->flags & BLOCK_NEEDS_FREE) return retain(&block->flags), block;
  if (block->flags & BLOCK_IS_GLOBAL) return block;
  struct Block_layout *copy = malloc(block->descriptor->size);
  if (!copy) return NULL;
  memmove(copy, block, block->descriptor->size);
  copy->flags = (copy->flags & ~(BLOCK_REFCOUNT_MASK | BLOCK_DEALLOCATING)) | BLOCK_NEEDS_FREE | 2;
  if (copy->flags & BLOCK_HAS_COPY_DISPOSE) copy->descriptor->copy(copy, block);
  copy->isa = _NSConcreteMallocBlock;
  return copy;
}

void _Block_release(const void *object) {
  struct Block_layout *block = (struct Block_layout *)object;
  if (!block || block->flags & BLOCK_IS_GLOBAL || !(block->flags & BLOCK_NEEDS_FREE) || !release(&block->flags)) return;
  if (block->flags & BLOCK_HAS_COPY_DISPOSE) block->descriptor->dispose(block);
  free(block);
}

/* A `__block` variable moves to the heap with the first block that is copied. */
static struct Block_byref *byref_copy(struct Block_byref *from) {
  if (from->forwarding->flags & BLOCK_NEEDS_FREE) return retain(&from->forwarding->flags), from->forwarding;
  struct Block_byref *copy = malloc(from->size);
  if (!copy) abort();
  memcpy(copy, from, sizeof(void *) * 3);
  copy->isa = NULL;
  /* One reference for the stack and one for the block. */
  copy->flags = from->flags | BLOCK_NEEDS_FREE | 4;
  copy->size = from->size;
  copy->forwarding = from->forwarding = copy;
  /* The helpers, if there are any, and the variable. */
  memcpy((char *)copy + 24, (char *)from + 24, from->size - 24);
  if (from->flags & BLOCK_HAS_COPY_DISPOSE) from->keep(copy, from);
  return copy;
}
static void byref_release(struct Block_byref *byref) {
  byref = byref->forwarding;
  if (!(byref->flags & BLOCK_NEEDS_FREE) || !release(&byref->flags)) return;
  if (byref->flags & BLOCK_HAS_COPY_DISPOSE) byref->destroy(byref);
  free(byref);
}

void _Block_object_assign(void *to, const void *object, const int flags) {
  switch (flags & (BLOCK_BYREF_CALLER | BLOCK_FIELD_IS_OBJECT | BLOCK_FIELD_IS_BLOCK | BLOCK_FIELD_IS_BYREF | BLOCK_FIELD_IS_WEAK)) {
    case BLOCK_FIELD_IS_OBJECT: retain_object(object); *(const void **)to = object; break;
    case BLOCK_FIELD_IS_BLOCK: *(void **)to = _Block_copy(object); break;
    case BLOCK_FIELD_IS_BYREF:
    case BLOCK_FIELD_IS_BYREF | BLOCK_FIELD_IS_WEAK: *(void **)to = byref_copy((struct Block_byref *)object); break;
    /* A `__block` variable does not own its object without ARC. */
    default: *(const void **)to = object;
  }
}
void _Block_object_dispose(const void *object, const int flags) {
  switch (flags & (BLOCK_BYREF_CALLER | BLOCK_FIELD_IS_OBJECT | BLOCK_FIELD_IS_BLOCK | BLOCK_FIELD_IS_BYREF | BLOCK_FIELD_IS_WEAK)) {
    case BLOCK_FIELD_IS_OBJECT: release_object(object); break;
    case BLOCK_FIELD_IS_BLOCK: _Block_release(object); break;
    case BLOCK_FIELD_IS_BYREF:
    case BLOCK_FIELD_IS_BYREF | BLOCK_FIELD_IS_WEAK: byref_release((struct Block_byref *)object); break;
  }
}

int _Block_has_signature(void *block) { return (((struct Block_layout *)block)->flags & BLOCK_HAS_SIGNATURE) != 0; }
const char *_Block_signature(void *object) {
  struct Block_layout *block = object;
  if (!_Block_has_signature(object)) return NULL;
  char *at = (char *)block->descriptor + 16;
  return *(const char **)(block->flags & BLOCK_HAS_COPY_DISPOSE ? at + 16 : at);
}
unsigned long Block_size(void *block) { return ((struct Block_layout *)block)->descriptor->size; }

// A block that runs when the program ends.
struct called { void *isa; int32_t flags, reserved; void (*invoke)(void *); };
extern int __cxa_atexit(void (*)(void *), void *, void *);
static void call_at_exit(void *block) { ((struct called *)block)->invoke(block); }
int atexit_b(void *block) { return __cxa_atexit(call_at_exit, _Block_copy(block), 0); }
