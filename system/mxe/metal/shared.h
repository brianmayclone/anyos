// Memory of the program behind buffers and textures, for drivers that cannot take it as it is.
#pragma once
#include "device.h"
#include <mutex>
#include <set>

namespace metal {
/// A buffer over memory of the program, in whole pages. NULL if that does not work.
Buffer *share(uint64_t bytes, void *theirs);
void give_back(Buffer *b);
/// While this exists, the program gives no memory back.
std::unique_lock<std::mutex> keep_memory();

/// A graphics card draws into pictures of its own arrangement. A texture in a buffer is such a picture there. It gets
/// the contents of the buffer before each use and brings back what was drawn.
struct Beside {
  std::set<Texture *> right;    // pictures with the present contents of their buffer
  std::set<Texture *> changed;  // by drawing, until the pass ends
  std::set<Buffer *> outside;   // that the commands use and that lie over memory of the program. Some may need copies, see copied.h
  void uses(Buffer *b) { if (b->whole) b = b->whole; if (b->place) outside.insert(b); }
};
/// The texture that owns the picture, if it stands beside a buffer. Else NULL.
Texture *beside(Texture *t);
void fetch(VkCommandBuffer c, Beside &b, Texture *t);
void store(VkCommandBuffer c, Beside &b, Texture *t);
}  // namespace metal
