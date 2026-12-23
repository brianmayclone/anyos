/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Block.h>
#include <stdint.h>
/* Layout that the compiler generates, see the block ABI in the Clang documentation. */
enum {
  BLOCK_DEALLOCATING = 1, BLOCK_REFCOUNT_MASK = 0xfffe, BLOCK_NEEDS_FREE = 1 << 24, BLOCK_HAS_COPY_DISPOSE = 1 << 25,
  BLOCK_HAS_CTOR = 1 << 26, BLOCK_IS_GLOBAL = 1 << 28, BLOCK_USE_STRET = 1 << 29, BLOCK_HAS_SIGNATURE = 1 << 30,
  BLOCK_FIELD_IS_OBJECT = 3, BLOCK_FIELD_IS_BLOCK = 7, BLOCK_FIELD_IS_BYREF = 8, BLOCK_FIELD_IS_WEAK = 16, BLOCK_BYREF_CALLER = 128
};
struct Block_descriptor { unsigned long reserved, size; void (*copy)(void *, const void *); void (*dispose)(const void *); };
struct Block_layout { void *isa; volatile int32_t flags; int32_t reserved; void (*invoke)(void *, ...); struct Block_descriptor *descriptor; };
struct Block_byref {
  void *isa; struct Block_byref *forwarding; volatile int32_t flags; uint32_t size;
  void (*keep)(struct Block_byref *, struct Block_byref *); void (*destroy)(struct Block_byref *);
};
__BEGIN_DECLS
/* Set by the Objective-C runtime. */
void _Block_use_objects(void (*retain)(const void *), void (*release)(const void *));
extern void *_NSConcreteMallocBlock[32]; extern void *_NSConcreteAutoBlock[32];
extern void *_NSConcreteFinalizingBlock[32]; extern void *_NSConcreteWeakBlockVariable[32];
const char *_Block_signature(void *); int _Block_has_signature(void *); unsigned long Block_size(void *);
__END_DECLS
