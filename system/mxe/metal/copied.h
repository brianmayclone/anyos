// Buffers over memory that stays where it is, with copies before and after the card uses it.
#pragma once
#include "shared.h"

namespace metal {
/// For memory that another process has as well, and for memory that the program may only read. Both cannot change places
/// with that of a card. NULL if the program may not read all of it. These functions are called with the lock of shared.cpp.
Buffer *copied(void *theirs, uint64_t bytes);
void end_copied(Buffer *b);
/// `place` is memory of the card already, `contents` that of the program.
bool begin_copies(Buffer *b, bool writable);
/// A buffer with copies over all of this. NULL if there is none.
Buffer *copied_already(uintptr_t at, uintptr_t end);
/// The program gives this memory back.
void forget_copied(uintptr_t at, uint64_t bytes);

/// Before the card runs commands, and after they have ended. `all` may have buffers without copies.
void bring(const std::set<Buffer *> &all);
void collect(const std::set<Buffer *> &all);
}  // namespace metal
