// Memory of the program behind buffers and textures, for drivers that cannot take it as it is.
#pragma once
#include "device.h"
#include <set>

namespace metal {
/// A buffer over memory of the program, in whole pages. NULL if that does not work.
Buffer *share(uint64_t bytes, void *theirs);
void give_back(Buffer *b);

/// A graphics card draws into pictures of its own arrangement. A texture in a buffer is such a picture there. It gets
/// the contents of the buffer before each use and brings back what was drawn.
struct Beside {
  std::set<Texture *> right;    // pictures with the present contents of their buffer
  std::set<Texture *> changed;  // by drawing, until the pass ends
};
/// The texture that owns the picture, if it stands beside a buffer. Else NULL.
Texture *beside(Texture *t);
void fetch(VkCommandBuffer c, Beside &b, Texture *t);
void store(VkCommandBuffer c, Beside &b, Texture *t);
}  // namespace metal
